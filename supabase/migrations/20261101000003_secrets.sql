-- ============================================================================
-- MIGRATION 003: ZERO-KNOWLEDGE VAULT & WORKSPACE SECRET STORE
-- Version: 20261101000003
-- Architecture: Vault KEK -> per-workspace DEK -> X25519 sealed per-device
-- ============================================================================

CREATE EXTENSION IF NOT EXISTS pgsodium;

CREATE SCHEMA IF NOT EXISTS secrets;
GRANT USAGE ON SCHEMA secrets TO postgres, anon, authenticated, service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA secrets GRANT ALL ON TABLES TO postgres, service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA secrets GRANT ALL ON FUNCTIONS TO postgres, service_role;

-- ----------------------------------------------------------------------------
-- 1. Internal Helpers
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION secrets._kek()
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = vault, pg_temp AS $$
DECLARE
    v_kek TEXT;
BEGIN
    SELECT decrypted_secret INTO v_kek
    FROM vault.decrypted_secrets
    WHERE name = 'operon_secrets_kek'
    LIMIT 1;
    IF v_kek IS NULL THEN
        RAISE EXCEPTION 'Secret Store KEK not provisioned (vault secret "operon_secrets_kek")';
    END IF;
    RETURN v_kek;
END;
$$;

CREATE OR REPLACE FUNCTION secrets._b64(b BYTEA) RETURNS TEXT
LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT replace(encode(b, 'base64'), E'\n', '')
$$;

CREATE OR REPLACE FUNCTION secrets._unb64(t TEXT) RETURNS BYTEA
LANGUAGE sql IMMUTABLE SET search_path = pg_catalog AS $$
    SELECT decode(replace(t, E'\n', ''), 'base64')
$$;

-- ----------------------------------------------------------------------------
-- 2. Tables
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS secrets.workspace_keys (
    workspace_id UUID PRIMARY KEY REFERENCES public.workspaces(id) ON DELETE CASCADE,
    dek_enc      BYTEA NOT NULL,
    key_version  INT NOT NULL DEFAULT 1,
    rotated_at   TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS secrets.credentials (
    id           UUID PRIMARY KEY DEFAULT extensions.gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    ciphertext   BYTEA NOT NULL, -- XChaCha20/XSalsa20-Poly1305 encrypted client-side
    nonce        BYTEA NOT NULL, -- 24 bytes
    key_version  INT NOT NULL DEFAULT 1,
    created_by   UUID,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    CONSTRAINT uq_secrets_credentials_workspace_name UNIQUE (workspace_id, name)
);

CREATE TABLE IF NOT EXISTS secrets.devices (
    device_id    UUID PRIMARY KEY REFERENCES operon.devices(id) ON DELETE CASCADE,
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    public_key   BYTEA NOT NULL, -- 32B X25519
    wrapped_dek  BYTEA,
    key_version  INT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    rotated_at   TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_secrets_credentials_workspace ON secrets.credentials (workspace_id, name);

-- Deny direct table access; expose only via public.secret_* RPCs
ALTER TABLE secrets.credentials    ENABLE ROW LEVEL SECURITY;
ALTER TABLE secrets.workspace_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE secrets.devices        ENABLE ROW LEVEL SECURITY;

REVOKE ALL ON secrets.credentials    FROM anon, authenticated;
REVOKE ALL ON secrets.workspace_keys FROM anon, authenticated;
REVOKE ALL ON secrets.devices        FROM anon, authenticated;

-- ----------------------------------------------------------------------------
-- 3. DEK & Device Verification Helpers
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION secrets._get_dek(p_workspace_id UUID)
RETURNS BYTEA
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, extensions, pg_temp AS $$
DECLARE
    v_enc BYTEA;
    v_hex TEXT;
BEGIN
    SELECT dek_enc INTO v_enc FROM secrets.workspace_keys WHERE workspace_id = p_workspace_id;
    IF v_enc IS NULL THEN
        v_hex := encode(extensions.gen_random_bytes(32), 'hex');
        INSERT INTO secrets.workspace_keys (workspace_id, dek_enc)
        VALUES (p_workspace_id, extensions.pgp_sym_encrypt(v_hex, secrets._kek()))
        ON CONFLICT (workspace_id) DO NOTHING;
        SELECT dek_enc INTO v_enc FROM secrets.workspace_keys WHERE workspace_id = p_workspace_id;
    END IF;
    RETURN decode(extensions.pgp_sym_decrypt(v_enc, secrets._kek()), 'hex');
END;
$$;

CREATE OR REPLACE FUNCTION secrets._verify_device(p_device_id UUID, p_device_token TEXT)
RETURNS UUID
LANGUAGE sql SECURITY DEFINER SET search_path = operon, pg_temp AS $$
    SELECT operon._verify_device(p_device_id, p_device_token);
$$;

-- ----------------------------------------------------------------------------
-- 4. Device-Authenticated Domain Functions & Public RPC Wrappers
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.secret_register_device(p_device_id UUID, p_device_token TEXT, p_public_key TEXT)
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, pgsodium, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_pub          BYTEA;
    v_dek          BYTEA;
    v_sealed       BYTEA;
BEGIN
    v_pub := secrets._unb64(p_public_key);
    IF octet_length(v_pub) <> 32 THEN
        RAISE EXCEPTION 'X25519 public key must be 32 bytes';
    END IF;
    v_workspace_id := secrets._verify_device(p_device_id, p_device_token);
    v_dek := secrets._get_dek(v_workspace_id);
    v_sealed := pgsodium.crypto_box_seal(v_dek, v_pub);

    INSERT INTO secrets.devices (device_id, workspace_id, public_key, wrapped_dek, key_version, rotated_at)
    VALUES (p_device_id, v_workspace_id, v_pub, v_sealed, 1, timezone('utc'::text, now()))
    ON CONFLICT (device_id) DO UPDATE SET
        public_key   = EXCLUDED.public_key,
        workspace_id = EXCLUDED.workspace_id,
        wrapped_dek  = EXCLUDED.wrapped_dek,
        rotated_at   = timezone('utc'::text, now());

    RETURN secrets._b64(v_sealed);
END;
$$;

CREATE OR REPLACE FUNCTION public.secret_deliver_dek(p_device_id UUID, p_device_token TEXT)
RETURNS TEXT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, pgsodium, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_pub          BYTEA;
    v_dek          BYTEA;
    v_sealed       BYTEA;
BEGIN
    v_workspace_id := secrets._verify_device(p_device_id, p_device_token);
    SELECT public_key INTO v_pub FROM secrets.devices WHERE device_id = p_device_id;
    IF v_pub IS NULL THEN
        RAISE EXCEPTION 'Device public key not registered — run secret_register_device first';
    END IF;
    v_dek := secrets._get_dek(v_workspace_id);
    v_sealed := pgsodium.crypto_box_seal(v_dek, v_pub);
    UPDATE secrets.devices SET wrapped_dek = v_sealed, rotated_at = timezone('utc'::text, now())
    WHERE device_id = p_device_id;
    RETURN secrets._b64(v_sealed);
END;
$$;

CREATE OR REPLACE FUNCTION public.secret_put(
    p_device_id UUID, p_device_token TEXT, p_name TEXT, p_ciphertext TEXT, p_nonce TEXT
)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_kv           INT;
    v_ct           BYTEA := secrets._unb64(p_ciphertext);
    v_nonce        BYTEA := secrets._unb64(p_nonce);
BEGIN
    IF p_name IS NULL OR btrim(p_name) = '' THEN
        RAISE EXCEPTION 'Secret name must not be empty';
    END IF;
    IF octet_length(v_nonce) <> 24 THEN
        RAISE EXCEPTION 'nonce must be 24 bytes';
    END IF;
    v_workspace_id := secrets._verify_device(p_device_id, p_device_token);
    SELECT key_version INTO v_kv FROM secrets.workspace_keys WHERE workspace_id = v_workspace_id;

    INSERT INTO secrets.credentials (workspace_id, name, ciphertext, nonce, key_version)
    VALUES (v_workspace_id, btrim(p_name), v_ct, v_nonce, COALESCE(v_kv, 1))
    ON CONFLICT (workspace_id, name) DO UPDATE SET
        ciphertext  = EXCLUDED.ciphertext,
        nonce       = EXCLUDED.nonce,
        key_version = EXCLUDED.key_version,
        updated_at  = timezone('utc'::text, now());
END;
$$;

CREATE OR REPLACE FUNCTION public.secret_list(p_device_id UUID, p_device_token TEXT)
RETURNS TABLE(name TEXT, updated_at TIMESTAMPTZ, key_version INT)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
BEGIN
    v_workspace_id := secrets._verify_device(p_device_id, p_device_token);
    RETURN QUERY
    SELECT c.name, c.updated_at, c.key_version
    FROM secrets.credentials c
    WHERE c.workspace_id = v_workspace_id
    ORDER BY c.name;
END;
$$;

CREATE OR REPLACE FUNCTION public.secret_fetch(p_device_id UUID, p_device_token TEXT)
RETURNS TABLE(name TEXT, ciphertext TEXT, nonce TEXT, key_version INT)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
BEGIN
    v_workspace_id := secrets._verify_device(p_device_id, p_device_token);
    RETURN QUERY
    SELECT c.name, secrets._b64(c.ciphertext), secrets._b64(c.nonce), c.key_version
    FROM secrets.credentials c
    WHERE c.workspace_id = v_workspace_id
    ORDER BY c.name;
END;
$$;

CREATE OR REPLACE FUNCTION public.secret_rotate(p_device_id UUID, p_device_token TEXT)
RETURNS INT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = secrets, public, pgsodium, extensions, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_old          BYTEA;
    v_new          BYTEA;
    v_count        INT := 0;
    v_plain        BYTEA;
    v_nonce        BYTEA;
    d              RECORD;
    r              RECORD;
BEGIN
    v_workspace_id := secrets._verify_device(p_device_id, p_device_token);
    v_old := secrets._get_dek(v_workspace_id);
    v_new := extensions.gen_random_bytes(32);

    FOR r IN SELECT id, ciphertext, nonce FROM secrets.credentials WHERE workspace_id = v_workspace_id LOOP
        v_plain := pgsodium.crypto_aead_ietf_decrypt(r.ciphertext, ''::bytea, r.nonce, v_old);
        v_nonce := extensions.gen_random_bytes(24);
        UPDATE secrets.credentials
        SET ciphertext  = pgsodium.crypto_aead_ietf_encrypt(v_plain, ''::bytea, v_nonce, v_new),
            nonce       = v_nonce,
            key_version = key_version + 1,
            updated_at  = timezone('utc'::text, now())
        WHERE id = r.id;
        v_count := v_count + 1;
    END LOOP;

    UPDATE secrets.workspace_keys
    SET dek_enc     = extensions.pgp_sym_encrypt(encode(v_new, 'hex'), secrets._kek()),
        key_version = key_version + 1,
        rotated_at  = timezone('utc'::text, now())
    WHERE workspace_id = v_workspace_id;

    FOR d IN SELECT device_id, public_key FROM secrets.devices WHERE workspace_id = v_workspace_id LOOP
        UPDATE secrets.devices
        SET wrapped_dek = pgsodium.crypto_box_seal(v_new, d.public_key),
            rotated_at  = timezone('utc'::text, now())
        WHERE device_id = d.device_id;
    END LOOP;

    RETURN v_count;
END;
$$;

GRANT EXECUTE ON FUNCTION public.secret_register_device(UUID, TEXT, TEXT)       TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.secret_deliver_dek(UUID, TEXT)                 TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.secret_put(UUID, TEXT, TEXT, TEXT, TEXT)       TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.secret_list(UUID, TEXT)                        TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.secret_fetch(UUID, TEXT)                       TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.secret_rotate(UUID, TEXT)                      TO anon, authenticated, service_role;

INSERT INTO public.permissions (id, module, description) VALUES
    ('secrets:credentials:read',   'vault', 'View workspace credential names and key versions'),
    ('secrets:credentials:manage', 'vault', 'Create, update, delete, and sync workspace secrets'),
    ('secrets:store:rotate',       'vault', 'Rotate workspace DEK and re-seal for enrolled devices')
ON CONFLICT (id) DO UPDATE SET description = EXCLUDED.description, module = EXCLUDED.module;

INSERT INTO public.role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM public.roles r
CROSS JOIN (VALUES
    ('secrets:credentials:read'),
    ('secrets:credentials:manage'),
    ('secrets:store:rotate')
) AS p(id)
WHERE r.workspace_id IS NULL AND r.name IN ('owner', 'admin')
ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO public.role_permissions (role_id, permission_id)
SELECT r.id, 'secrets:credentials:read' FROM public.roles r
WHERE r.workspace_id IS NULL AND r.name = 'member'
ON CONFLICT (role_id, permission_id) DO NOTHING;

SELECT public.register_plugin(
    'vault',
    'Vault & Secrets',
    '2.0.0',
    'secrets',
    ARRAY['identity', 'operon']::TEXT[],
    'Zero-knowledge workspace secret store (Vault KEK -> per-workspace DEK -> device-sealed)',
    FALSE,
    '{"protocol": "operon.vault.v2"}'::jsonb
);
