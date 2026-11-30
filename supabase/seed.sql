-- ============================================================================
-- SUPABASE SEED DATA: OPERON ECOSYSTEM (DEVELOPMENT & QA)
-- Universal Password for test accounts: TestPassword123!
-- ============================================================================

SET search_path = public, extensions, auth;

-- 1. Auth Users & Public Profiles
DO $$
DECLARE
    v_admin_id UUID := 'a0000000-0000-0000-0000-000000000001';
    v_owner_id UUID := 'a0000000-0000-0000-0000-000000000002';
    v_dev_id   UUID := 'a0000000-0000-0000-0000-000000000003';
    v_guest_id UUID := 'a0000000-0000-0000-0000-000000000004';
    v_pwd_hash TEXT := extensions.crypt('TestPassword123!', extensions.gen_salt('bf', 10));
BEGIN
    IF EXISTS (SELECT 1 FROM information_schema.tables WHERE table_schema = 'auth' AND table_name = 'users') THEN
        INSERT INTO auth.users (
            id, instance_id, aud, role, email, encrypted_password, email_confirmed_at,
            raw_app_meta_data, raw_user_meta_data, created_at, updated_at,
            confirmation_token, recovery_token, email_change_token_new, email_change
        ) VALUES
            (v_admin_id, '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated', 'admin@operon.tuquet.com', v_pwd_hash, now(),
             '{"provider":"email","providers":["email"],"platform_role":"superadmin"}'::jsonb,
             '{"full_name":"System Administrator","avatar_url":""}'::jsonb, now(), now(), '', '', '', ''),
            (v_owner_id, '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated', 'owner@operon.tuquet.com', v_pwd_hash, now(),
             '{"provider":"email","providers":["email"]}'::jsonb,
             '{"full_name":"Enterprise Owner","avatar_url":""}'::jsonb, now(), now(), '', '', '', ''),
            (v_dev_id,   '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated', 'dev@operon.tuquet.com', v_pwd_hash, now(),
             '{"provider":"email","providers":["email"]}'::jsonb,
             '{"full_name":"Automation Engineer","avatar_url":""}'::jsonb, now(), now(), '', '', '', ''),
            (v_guest_id, '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated', 'guest@operon.tuquet.com', v_pwd_hash, now(),
             '{"provider":"email","providers":["email"]}'::jsonb,
             '{"full_name":"Sandbox Guest","avatar_url":""}'::jsonb, now(), now(), '', '', '', '')
        ON CONFLICT (id) DO UPDATE SET
            encrypted_password = EXCLUDED.encrypted_password,
            email = EXCLUDED.email,
            raw_app_meta_data = EXCLUDED.raw_app_meta_data,
            raw_user_meta_data = EXCLUDED.raw_user_meta_data,
            updated_at = now();

        IF EXISTS (SELECT 1 FROM information_schema.tables WHERE table_schema = 'auth' AND table_name = 'identities') THEN
            INSERT INTO auth.identities (id, provider_id, user_id, identity_data, provider, last_sign_in_at, created_at, updated_at) VALUES
                (gen_random_uuid(), v_admin_id::text, v_admin_id, jsonb_build_object('sub', v_admin_id::text, 'email', 'admin@operon.tuquet.com'), 'email', now(), now(), now()),
                (gen_random_uuid(), v_owner_id::text, v_owner_id, jsonb_build_object('sub', v_owner_id::text, 'email', 'owner@operon.tuquet.com'), 'email', now(), now(), now()),
                (gen_random_uuid(), v_dev_id::text,   v_dev_id,   jsonb_build_object('sub', v_dev_id::text,   'email', 'dev@operon.tuquet.com'),   'email', now(), now(), now()),
                (gen_random_uuid(), v_guest_id::text, v_guest_id, jsonb_build_object('sub', v_guest_id::text, 'email', 'guest@operon.tuquet.com'), 'email', now(), now(), now())
            ON CONFLICT (provider_id, provider) DO NOTHING;
        END IF;
    END IF;

    INSERT INTO public.profiles (id, email, full_name, avatar_url) VALUES
        (v_admin_id, 'admin@operon.tuquet.com', 'System Administrator', ''),
        (v_owner_id, 'owner@operon.tuquet.com', 'Enterprise Owner', ''),
        (v_dev_id,   'dev@operon.tuquet.com',   'Automation Engineer', ''),
        (v_guest_id, 'guest@operon.tuquet.com', 'Sandbox Guest', '')
    ON CONFLICT (id) DO UPDATE SET email = EXCLUDED.email, full_name = EXCLUDED.full_name;
END $$;

-- 2. Workspaces & Memberships
INSERT INTO public.workspaces (id, slug, name, status, metadata, created_by) VALUES
    ('b0000000-0000-0000-0000-000000000001', 'corp', 'Enterprise Corp', 'active', '{"plan":"enterprise","region":"ap-southeast-1"}'::jsonb, 'a0000000-0000-0000-0000-000000000001'),
    ('b0000000-0000-0000-0000-000000000002', 'personal-dev', 'Personal Sandbox', 'active', '{"plan":"free","region":"ap-southeast-1"}'::jsonb, 'a0000000-0000-0000-0000-000000000004')
ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, slug = EXCLUDED.slug, metadata = EXCLUDED.metadata;

INSERT INTO public.workspace_members (id, workspace_id, user_id, status) VALUES
    ('e0000000-0000-0000-0000-000000000001', 'b0000000-0000-0000-0000-000000000001', 'a0000000-0000-0000-0000-000000000001', 'active'),
    ('e0000000-0000-0000-0000-000000000002', 'b0000000-0000-0000-0000-000000000001', 'a0000000-0000-0000-0000-000000000002', 'active'),
    ('e0000000-0000-0000-0000-000000000003', 'b0000000-0000-0000-0000-000000000001', 'a0000000-0000-0000-0000-000000000003', 'active'),
    ('e0000000-0000-0000-0000-000000000004', 'b0000000-0000-0000-0000-000000000002', 'a0000000-0000-0000-0000-000000000004', 'active')
ON CONFLICT (workspace_id, user_id) DO UPDATE SET status = EXCLUDED.status;

INSERT INTO public.member_roles (member_id, role_id, workspace_id) VALUES
    ('e0000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000001', 'b0000000-0000-0000-0000-000000000001'),
    ('e0000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000001', 'b0000000-0000-0000-0000-000000000001'),
    ('e0000000-0000-0000-0000-000000000003', '00000000-0000-0000-0000-000000000003', 'b0000000-0000-0000-0000-000000000001'),
    ('e0000000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000001', 'b0000000-0000-0000-0000-000000000002')
ON CONFLICT (member_id, role_id) DO NOTHING;

-- 3. Proxies & Browser Profiles (unlocked, ready for lease acquisition)
INSERT INTO operon.proxies (id, workspace_id, host, port, protocol, country_code, city, status, latency_ms, tags, is_residential)
SELECT ('f0000000-0000-0000-0000-' || LPAD(i::text, 12, '0'))::uuid,
       'b0000000-0000-0000-0000-000000000001',
       '103.142.' || (100 + i) || '.45', 8000 + i, 'socks5',
       (ARRAY['VN', 'SG', 'US', 'JP'])[1 + (i % 4)],
       (ARRAY['Hanoi', 'Singapore', 'San Jose', 'Tokyo'])[1 + (i % 4)],
       'active', 35 + (i * 12), ARRAY['Seed-Pool'], (i % 2 = 0)
FROM generate_series(1, 5) AS i
ON CONFLICT (id) DO UPDATE SET status = 'active', latency_ms = EXCLUDED.latency_ms;

INSERT INTO operon.browser_profiles (
    id, workspace_id, name, browser_type, engine_version,
    fingerprint_seed, os_platform, os_version, browser_brand,
    cpu_cores, ram_gb, timezone, locale, accept_languages,
    webrtc_mode, status, proxy_id, locked_by_device_id
) VALUES
    ('c0000000-0000-0000-0000-000000000001', 'b0000000-0000-0000-0000-000000000001', 'FB-Lead-Harvester-01', 'chromium', '148.0.7778.215', 133742, 'windows', '10.0.0', 'Chrome', 8, 16, 'Asia/Ho_Chi_Minh', 'vi-VN', 'vi-VN,vi,en-US,en', 'proxy_shielded', 'idle', 'f0000000-0000-0000-0000-000000000001', NULL),
    ('c0000000-0000-0000-0000-000000000002', 'b0000000-0000-0000-0000-000000000001', 'Shopee-Price-Tracker-02', 'chromium', '148.0.7778.215', 998877, 'windows', '10.0.0', 'Chrome', 8, 16, 'Asia/Ho_Chi_Minh', 'vi-VN', 'vi-VN,vi,en-US,en', 'proxy_shielded', 'idle', 'f0000000-0000-0000-0000-000000000002', NULL)
ON CONFLICT (id) DO UPDATE SET status = 'idle', locked_by_device_id = NULL;

-- 4. Sample Workflow
INSERT INTO operon.workflows (id, workspace_id, name, description, version, status, graph_data, settings, created_by)
VALUES (
    'fb000000-0000-0000-0000-000000000001',
    'b0000000-0000-0000-0000-000000000001',
    'Smoke Test: Example Domain Verification',
    'Open example.com in Chromium and verify DOM connectivity',
    '1.0.0', 'published',
    jsonb_build_object(
        'nodes', jsonb_build_array(
            jsonb_build_object('id', 'node-trigger', 'label', 'trigger', 'data', jsonb_build_object('type', 'manual')),
            jsonb_build_object('id', 'node-new-tab', 'label', 'new-tab', 'data', jsonb_build_object('url', 'https://example.com', 'active', true)),
            jsonb_build_object('id', 'node-delay', 'label', 'delay', 'data', jsonb_build_object('time', 1500))
        ),
        'edges', jsonb_build_array(
            jsonb_build_object('id', 'edge-1', 'source', 'node-trigger', 'target', 'node-new-tab'),
            jsonb_build_object('id', 'edge-2', 'source', 'node-new-tab', 'target', 'node-delay')
        )
    ),
    '{"timeout_sec": 30}'::jsonb,
    'a0000000-0000-0000-0000-000000000001'
)
ON CONFLICT (id) DO UPDATE SET graph_data = EXCLUDED.graph_data;

-- 5. Provision Vault KEK
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM vault.decrypted_secrets WHERE name = 'operon_secrets_kek') THEN
        PERFORM vault.create_secret(
            encode(extensions.gen_random_bytes(32), 'hex'),
            'operon_secrets_kek',
            'Platform Master KEK for Secrets Store'
        );
    END IF;
END $$;
