-- ============================================================================
-- MIGRATION 002: OPERON CORE & BROWSER SANDBOX ENGINE
-- Version: 20261101000002
-- Architecture: Dedicated schema `operon` + `public.*` RPC perimeter
-- ============================================================================

CREATE SCHEMA IF NOT EXISTS operon;
GRANT USAGE ON SCHEMA operon TO postgres, anon, authenticated, service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA operon GRANT ALL ON TABLES TO postgres, service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA operon GRANT ALL ON FUNCTIONS TO postgres, service_role;
ALTER DEFAULT PRIVILEGES IN SCHEMA operon GRANT ALL ON SEQUENCES TO postgres, service_role;

-- ----------------------------------------------------------------------------
-- 1. Domain Enums
-- ----------------------------------------------------------------------------
DO $$ BEGIN
    CREATE TYPE operon.device_status AS ENUM ('online', 'offline', 'busy', 'error');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE operon.proxy_protocol AS ENUM ('http', 'https', 'socks5');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE operon.job_status AS ENUM ('pending', 'running', 'completed', 'failed', 'cancelled');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

-- ----------------------------------------------------------------------------
-- 2. Tables (operon schema)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS operon.releases (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    version      VARCHAR(32) NOT NULL UNIQUE,
    channel      VARCHAR(32) NOT NULL DEFAULT 'stable',
    download_url TEXT NOT NULL,
    sha256       VARCHAR(64) NOT NULL,
    is_active    BOOLEAN NOT NULL DEFAULT true,
    metadata     JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS operon.fingerprint_templates (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name         VARCHAR(128) NOT NULL,
    os           VARCHAR(32) NOT NULL DEFAULT 'windows',
    browser_type VARCHAR(32) NOT NULL DEFAULT 'chrome',
    fingerprint  JSONB NOT NULL,
    is_public    BOOLEAN NOT NULL DEFAULT true,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS operon.proxies (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id   UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    name           VARCHAR(128),
    protocol       operon.proxy_protocol NOT NULL DEFAULT 'socks5',
    host           TEXT NOT NULL,
    port           INTEGER NOT NULL,
    username       TEXT,
    password       TEXT,
    country_code   VARCHAR(8),
    city           VARCHAR(64),
    status         VARCHAR(32) NOT NULL DEFAULT 'active',
    latency_ms     INTEGER,
    tags           TEXT[] NOT NULL DEFAULT '{}',
    is_residential BOOLEAN NOT NULL DEFAULT false,
    is_active      BOOLEAN NOT NULL DEFAULT true,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    CONSTRAINT uq_operon_proxy UNIQUE NULLS NOT DISTINCT (workspace_id, host, port, protocol, username)
);

CREATE TABLE IF NOT EXISTS operon.devices (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id        UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    name                VARCHAR(128) NOT NULL,
    machine_fingerprint TEXT NOT NULL,
    device_token_hash   TEXT NOT NULL,
    os_info             TEXT,
    cpu_cores           INTEGER,
    ram_mb              BIGINT,
    capabilities        JSONB NOT NULL DEFAULT '[]'::jsonb,
    ip_address          INET,
    status              operon.device_status NOT NULL DEFAULT 'online',
    specs               JSONB NOT NULL DEFAULT '{}'::jsonb,
    metadata            JSONB NOT NULL DEFAULT '{}'::jsonb,
    active_jobs         INTEGER NOT NULL DEFAULT 0,
    last_telemetry      JSONB NOT NULL DEFAULT '{}'::jsonb,
    last_heartbeat_at   TIMESTAMPTZ,
    enrolled_at         TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    CONSTRAINT uq_operon_device_fingerprint UNIQUE (workspace_id, machine_fingerprint)
);

CREATE TABLE IF NOT EXISTS operon.browser_profiles (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id        UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    name                VARCHAR(128) NOT NULL,
    browser_type        VARCHAR(32) NOT NULL DEFAULT 'chromium',
    engine_version      VARCHAR(64),
    release_id          UUID REFERENCES operon.releases(id) ON DELETE SET NULL,
    template_id         UUID REFERENCES operon.fingerprint_templates(id) ON DELETE SET NULL,
    proxy_id            UUID REFERENCES operon.proxies(id) ON DELETE SET NULL,
    proxy               TEXT,
    fingerprint_seed    BIGINT,
    screen_width        INTEGER DEFAULT 1920,
    screen_height       INTEGER DEFAULT 1080,
    device_pixel_ratio  DOUBLE PRECISION DEFAULT 1.0,
    os_platform         VARCHAR(32) DEFAULT 'windows',
    os_version          VARCHAR(32),
    browser_brand       VARCHAR(32) DEFAULT 'Chrome',
    cpu_cores           INTEGER DEFAULT 8,
    ram_gb              INTEGER DEFAULT 16,
    timezone            VARCHAR(64),
    locale              VARCHAR(32),
    accept_languages    TEXT,
    webrtc_mode         VARCHAR(32) DEFAULT 'proxy_shielded',
    status              VARCHAR(32) NOT NULL DEFAULT 'idle',
    locked_by_device_id UUID REFERENCES operon.devices(id) ON DELETE SET NULL,
    locked_at           TIMESTAMPTZ,
    storage_path        TEXT,
    storage_hash        VARCHAR(128),
    storage_size_bytes  BIGINT DEFAULT 0,
    cookies_count       INTEGER DEFAULT 0,
    fingerprint         JSONB NOT NULL DEFAULT '{}'::jsonb,
    cookies             JSONB NOT NULL DEFAULT '[]'::jsonb,
    storage_state       JSONB NOT NULL DEFAULT '{}'::jsonb,
    startup_urls        JSONB NOT NULL DEFAULT '[]'::jsonb,
    is_locked           BOOLEAN NOT NULL DEFAULT false,
    deleted_at          TIMESTAMPTZ,
    metadata            JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_by          UUID REFERENCES auth.users(id) ON DELETE SET NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS operon.active_sessions (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    device_id  UUID NOT NULL REFERENCES operon.devices(id) ON DELETE CASCADE,
    profile_id UUID NOT NULL REFERENCES operon.browser_profiles(id) ON DELETE CASCADE,
    cdp_port   INTEGER NOT NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    UNIQUE (device_id, profile_id)
);

CREATE TABLE IF NOT EXISTS operon.workflows (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    name         VARCHAR(128) NOT NULL,
    description  TEXT,
    version      VARCHAR(32) NOT NULL DEFAULT '1.0.0',
    status       VARCHAR(32) NOT NULL DEFAULT 'draft',
    graph_data   JSONB NOT NULL DEFAULT '{}'::jsonb,
    settings     JSONB NOT NULL DEFAULT '{}'::jsonb,
    deleted_at   TIMESTAMPTZ,
    created_by   UUID REFERENCES auth.users(id) ON DELETE SET NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS operon.jobs (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id     UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    workflow_id      UUID REFERENCES operon.workflows(id) ON DELETE SET NULL,
    device_id        UUID REFERENCES operon.devices(id) ON DELETE SET NULL,
    profile_id       UUID REFERENCES operon.browser_profiles(id) ON DELETE SET NULL,
    status           operon.job_status NOT NULL DEFAULT 'pending',
    parameters       JSONB NOT NULL DEFAULT '{}'::jsonb,
    result           JSONB NOT NULL DEFAULT '{}'::jsonb,
    error_message    TEXT,
    lease_expires_at TIMESTAMPTZ,
    started_at       TIMESTAMPTZ,
    finished_at      TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS operon.execution_logs (
    id         BIGSERIAL PRIMARY KEY,
    job_id     UUID NOT NULL REFERENCES operon.jobs(id) ON DELETE CASCADE,
    level      VARCHAR(16) NOT NULL DEFAULT 'info',
    message    TEXT NOT NULL,
    metadata   JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS operon.assets (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id       UUID REFERENCES operon.jobs(id) ON DELETE CASCADE,
    profile_id   UUID REFERENCES operon.browser_profiles(id) ON DELETE SET NULL,
    file_type    VARCHAR(32) NOT NULL DEFAULT 'screenshot',
    storage_path TEXT NOT NULL,
    metadata     JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

-- ----------------------------------------------------------------------------
-- 3. Indexes & Triggers
-- ----------------------------------------------------------------------------
CREATE INDEX IF NOT EXISTS idx_operon_proxies_workspace ON operon.proxies(workspace_id);
CREATE INDEX IF NOT EXISTS idx_operon_profiles_workspace ON operon.browser_profiles(workspace_id) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_operon_devices_workspace ON operon.devices(workspace_id);
CREATE INDEX IF NOT EXISTS idx_operon_workflows_workspace ON operon.workflows(workspace_id) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_operon_jobs_claim ON operon.jobs(workspace_id, status, lease_expires_at, created_at);
CREATE INDEX IF NOT EXISTS idx_operon_logs_job ON operon.execution_logs(job_id);

DROP TRIGGER IF EXISTS set_operon_proxies_updated_at ON operon.proxies;
CREATE TRIGGER set_operon_proxies_updated_at
    BEFORE UPDATE ON operon.proxies FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

DROP TRIGGER IF EXISTS set_operon_browser_profiles_updated_at ON operon.browser_profiles;
CREATE TRIGGER set_operon_browser_profiles_updated_at
    BEFORE UPDATE ON operon.browser_profiles FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

DROP TRIGGER IF EXISTS set_operon_workflows_updated_at ON operon.workflows;
CREATE TRIGGER set_operon_workflows_updated_at
    BEFORE UPDATE ON operon.workflows FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

-- ----------------------------------------------------------------------------
-- 4. Row-Level Security (authenticated workspace members + service_role)
-- ----------------------------------------------------------------------------
ALTER TABLE operon.proxies ENABLE ROW LEVEL SECURITY;
ALTER TABLE operon.browser_profiles ENABLE ROW LEVEL SECURITY;
ALTER TABLE operon.devices ENABLE ROW LEVEL SECURITY;
ALTER TABLE operon.workflows ENABLE ROW LEVEL SECURITY;
ALTER TABLE operon.jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE operon.execution_logs ENABLE ROW LEVEL SECURITY;

CREATE POLICY "Workspace members manage proxies" ON operon.proxies
    FOR ALL TO authenticated USING (public.is_workspace_member(workspace_id)) WITH CHECK (public.is_workspace_member(workspace_id));
CREATE POLICY "Workspace members manage browser profiles" ON operon.browser_profiles
    FOR ALL TO authenticated USING (public.is_workspace_member(workspace_id)) WITH CHECK (public.is_workspace_member(workspace_id));
CREATE POLICY "Workspace members view devices" ON operon.devices
    FOR ALL TO authenticated USING (public.is_workspace_member(workspace_id)) WITH CHECK (public.is_workspace_member(workspace_id));
CREATE POLICY "Workspace members view workflows" ON operon.workflows
    FOR SELECT TO authenticated USING (deleted_at IS NULL AND public.is_workspace_member(workspace_id));
CREATE POLICY "Workspace managers write workflows" ON operon.workflows
    FOR INSERT TO authenticated WITH CHECK (public.has_workspace_permission(workspace_id, 'operon:workflows:manage'));
CREATE POLICY "Workspace managers update workflows" ON operon.workflows
    FOR UPDATE TO authenticated USING (public.has_workspace_permission(workspace_id, 'operon:workflows:manage')) WITH CHECK (public.has_workspace_permission(workspace_id, 'operon:workflows:manage'));
CREATE POLICY "Workspace members manage jobs" ON operon.jobs
    FOR ALL TO authenticated USING (public.is_workspace_member(workspace_id)) WITH CHECK (public.is_workspace_member(workspace_id));
CREATE POLICY "Workspace members view execution logs" ON operon.execution_logs
    FOR SELECT TO authenticated USING (EXISTS (SELECT 1 FROM operon.jobs j WHERE j.id = execution_logs.job_id AND public.is_workspace_member(j.workspace_id)));

-- ----------------------------------------------------------------------------
-- 5. Internal Device Auth Helper
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION operon._verify_device(p_device_id UUID, p_device_token TEXT)
RETURNS UUID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, extensions, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_hash TEXT;
BEGIN
    IF p_device_id IS NULL OR p_device_token IS NULL OR btrim(p_device_token) = '' THEN
        RAISE EXCEPTION 'Invalid device credentials' USING ERRCODE = '28000';
    END IF;
    v_hash := encode(extensions.digest(p_device_token, 'sha256'), 'hex');
    SELECT workspace_id INTO v_workspace_id
    FROM operon.devices
    WHERE id = p_device_id AND device_token_hash = v_hash;
    IF v_workspace_id IS NULL THEN
        RAISE EXCEPTION 'Invalid device credentials' USING ERRCODE = '28000';
    END IF;
    RETURN v_workspace_id;
END;
$$;

-- ----------------------------------------------------------------------------
-- 6. Public Device & Fleet RPCs (called via /rest/v1/rpc/*)
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.enroll_device(
    p_machine_fingerprint TEXT,
    p_name TEXT,
    p_os_info TEXT DEFAULT NULL,
    p_cpu_cores INT DEFAULT NULL,
    p_ram_mb BIGINT DEFAULT NULL,
    p_capabilities JSONB DEFAULT '[]'::jsonb,
    p_metadata JSONB DEFAULT '{}'::jsonb,
    p_enrollment_token TEXT DEFAULT NULL
)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, public, extensions, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_raw_token    TEXT;
    v_token_hash   TEXT;
    v_device_id    UUID;
    v_assigned_name TEXT;
    v_meta_ws      UUID;
BEGIN
    IF p_machine_fingerprint IS NULL OR btrim(p_machine_fingerprint) = '' THEN
        RAISE EXCEPTION 'machine_fingerprint is required';
    END IF;

    IF p_enrollment_token IS NOT NULL AND btrim(p_enrollment_token) <> '' THEN
        SELECT id INTO v_workspace_id
        FROM public.workspaces
        WHERE id = public.safe_cast_uuid(btrim(p_enrollment_token))
           OR slug = btrim(p_enrollment_token)
        LIMIT 1;
    END IF;

    IF v_workspace_id IS NULL AND auth.uid() IS NOT NULL THEN
        v_meta_ws := public.safe_cast_uuid(p_metadata ->> 'workspace_id');
        IF v_meta_ws IS NOT NULL AND public.is_workspace_member(v_meta_ws) THEN
            v_workspace_id := v_meta_ws;
        ELSE
            SELECT wm.workspace_id INTO v_workspace_id
            FROM public.workspace_members wm
            WHERE wm.user_id = auth.uid() AND wm.status = 'active'
            ORDER BY wm.joined_at ASC
            LIMIT 1;
        END IF;
    END IF;

    IF v_workspace_id IS NULL THEN
        RAISE EXCEPTION 'Cannot resolve workspace for device enrollment (provide valid JWT or enrollment token)' USING ERRCODE = '28000';
    END IF;

    v_raw_token  := encode(extensions.gen_random_bytes(32), 'hex');
    v_token_hash := encode(extensions.digest(v_raw_token, 'sha256'), 'hex');
    v_assigned_name := COALESCE(NULLIF(btrim(p_name), ''), 'operon-device');

    INSERT INTO operon.devices (
        workspace_id, name, machine_fingerprint, device_token_hash,
        os_info, cpu_cores, ram_mb, capabilities, metadata, status, last_heartbeat_at
    ) VALUES (
        v_workspace_id, v_assigned_name, btrim(p_machine_fingerprint), v_token_hash,
        p_os_info, p_cpu_cores, p_ram_mb, COALESCE(p_capabilities, '[]'::jsonb), COALESCE(p_metadata, '{}'::jsonb),
        'online', timezone('utc'::text, now())
    )
    ON CONFLICT (workspace_id, machine_fingerprint) DO UPDATE SET
        name              = EXCLUDED.name,
        device_token_hash = EXCLUDED.device_token_hash,
        os_info           = EXCLUDED.os_info,
        cpu_cores         = EXCLUDED.cpu_cores,
        ram_mb            = EXCLUDED.ram_mb,
        capabilities      = EXCLUDED.capabilities,
        metadata          = EXCLUDED.metadata,
        status            = 'online',
        last_heartbeat_at = timezone('utc'::text, now())
    RETURNING id, name INTO v_device_id, v_assigned_name;

    RETURN jsonb_build_object(
        'device_id', v_device_id,
        'workspace_id', v_workspace_id,
        'device_token', v_raw_token,
        'name', v_assigned_name,
        'status', 'online',
        'config', '{}'::jsonb
    );
END;
$$;

CREATE OR REPLACE FUNCTION public.heartbeat(
    p_device_id UUID,
    p_device_token TEXT,
    p_active_jobs INT DEFAULT 0,
    p_telemetry JSONB DEFAULT '{}'::jsonb
)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, extensions, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
BEGIN
    BEGIN
        v_workspace_id := operon._verify_device(p_device_id, p_device_token);
    EXCEPTION WHEN OTHERS THEN
        RETURN jsonb_build_object('success', false, 'error', 'Invalid device credentials');
    END;

    UPDATE operon.devices
    SET status            = CASE WHEN COALESCE(p_active_jobs, 0) > 0 THEN 'busy'::operon.device_status ELSE 'online'::operon.device_status END,
        active_jobs       = COALESCE(p_active_jobs, 0),
        last_telemetry    = COALESCE(p_telemetry, '{}'::jsonb),
        last_heartbeat_at = timezone('utc'::text, now())
    WHERE id = p_device_id AND workspace_id = v_workspace_id;

    RETURN jsonb_build_object('success', true);
END;
$$;

CREATE OR REPLACE FUNCTION public.report_browser_inventory(
    p_device_id UUID,
    p_device_token TEXT,
    p_browsers JSONB DEFAULT '[]'::jsonb
)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, extensions, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_count INT := 0;
BEGIN
    v_workspace_id := operon._verify_device(p_device_id, p_device_token);
    v_count := COALESCE(jsonb_array_length(p_browsers), 0);

    UPDATE operon.devices
    SET metadata = jsonb_set(COALESCE(metadata, '{}'::jsonb), '{reported_browsers}', COALESCE(p_browsers, '[]'::jsonb)),
        last_heartbeat_at = timezone('utc'::text, now())
    WHERE id = p_device_id AND workspace_id = v_workspace_id;

    RETURN jsonb_build_object('success', true, 'synced', v_count);
END;
$$;

-- ----------------------------------------------------------------------------
-- 7. Public Browser Profile Pool, Proxy Credential & Lifecycle RPCs
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION operon._format_proxy_uri(
    p_protocol operon.proxy_protocol,
    p_host TEXT,
    p_port INT,
    p_username TEXT,
    p_password TEXT
)
RETURNS TEXT
LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE
        WHEN p_host IS NULL OR btrim(p_host) = '' OR p_port IS NULL THEN NULL
        WHEN COALESCE(NULLIF(p_username, ''), NULLIF(p_password, '')) IS NOT NULL THEN
            p_protocol::text || '://' || COALESCE(p_username, '') || ':' || COALESCE(p_password, '') || '@' || btrim(p_host) || ':' || p_port::text
        ELSE
            p_protocol::text || '://' || btrim(p_host) || ':' || p_port::text
    END;
$$;

CREATE OR REPLACE FUNCTION public.list_browsers(p_device_id UUID, p_device_token TEXT)
RETURNS TABLE (
    id UUID,
    name VARCHAR(128),
    status VARCHAR(32),
    fingerprint_seed BIGINT,
    os_platform VARCHAR(32),
    cpu_cores INTEGER,
    ram_gb INTEGER,
    proxy TEXT,
    timezone VARCHAR(64),
    locale VARCHAR(32),
    storage_path TEXT,
    storage_hash VARCHAR(128),
    storage_size_bytes BIGINT,
    cookies_count INTEGER,
    locked_by_device_id UUID,
    locked_at TIMESTAMPTZ,
    metadata JSONB
)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
BEGIN
    v_workspace_id := operon._verify_device(p_device_id, p_device_token);
    RETURN QUERY
    SELECT bp.id, bp.name, bp.status, bp.fingerprint_seed, bp.os_platform, bp.cpu_cores, bp.ram_gb,
           COALESCE(bp.proxy, operon._format_proxy_uri(px.protocol, px.host, px.port, px.username, px.password)) AS proxy,
           bp.timezone, bp.locale, bp.storage_path, bp.storage_hash, bp.storage_size_bytes,
           bp.cookies_count, bp.locked_by_device_id, bp.locked_at, bp.metadata
    FROM operon.browser_profiles bp
    LEFT JOIN operon.proxies px ON px.id = bp.proxy_id
    WHERE bp.workspace_id = v_workspace_id
      AND bp.deleted_at IS NULL
    ORDER BY bp.created_at DESC;
END;
$$;

CREATE OR REPLACE FUNCTION public.acquire_browser(
    p_browser_id UUID,
    p_device_id UUID,
    p_device_token TEXT
)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_bp           operon.browser_profiles%ROWTYPE;
    v_proxy_url    TEXT;
BEGIN
    v_workspace_id := operon._verify_device(p_device_id, p_device_token);

    SELECT * INTO v_bp
    FROM operon.browser_profiles
    WHERE id = p_browser_id
      AND workspace_id = v_workspace_id
      AND deleted_at IS NULL
    FOR UPDATE;

    IF v_bp.id IS NULL THEN
        RETURN jsonb_build_object('success', false, 'error', 'Browser profile not found');
    END IF;

    IF v_bp.locked_by_device_id IS NOT NULL AND v_bp.locked_by_device_id <> p_device_id THEN
        RETURN jsonb_build_object(
            'success', false,
            'error', 'Browser profile is currently locked',
            'locked_by_device_id', v_bp.locked_by_device_id,
            'locked_at', v_bp.locked_at
        );
    END IF;

    UPDATE operon.browser_profiles
    SET locked_by_device_id = p_device_id,
        locked_at           = timezone('utc'::text, now()),
        is_locked           = true,
        status              = 'running'
    WHERE id = v_bp.id
    RETURNING * INTO v_bp;

    SELECT operon._format_proxy_uri(px.protocol, px.host, px.port, px.username, px.password)
    INTO v_proxy_url
    FROM operon.proxies px
    WHERE px.id = v_bp.proxy_id;

    RETURN jsonb_build_object(
        'success', true,
        'browser', jsonb_set(to_jsonb(v_bp), '{proxy}', COALESCE(to_jsonb(COALESCE(v_bp.proxy, v_proxy_url)), 'null'::jsonb))
    );
END;
$$;

CREATE OR REPLACE FUNCTION public.release_browser(
    p_browser_id UUID,
    p_device_id UUID,
    p_device_token TEXT,
    p_storage_path TEXT DEFAULT NULL,
    p_storage_size_bytes BIGINT DEFAULT NULL,
    p_storage_hash TEXT DEFAULT NULL,
    p_cookies_count INT DEFAULT NULL,
    p_metadata JSONB DEFAULT NULL
)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_bp_id        UUID;
BEGIN
    v_workspace_id := operon._verify_device(p_device_id, p_device_token);

    UPDATE operon.browser_profiles
    SET locked_by_device_id = NULL,
        locked_at           = NULL,
        is_locked           = false,
        status              = 'idle',
        storage_path        = COALESCE(p_storage_path, storage_path),
        storage_size_bytes  = COALESCE(p_storage_size_bytes, storage_size_bytes),
        storage_hash        = COALESCE(p_storage_hash, storage_hash),
        cookies_count       = COALESCE(p_cookies_count, cookies_count),
        metadata            = COALESCE(p_metadata, metadata)
    WHERE id = p_browser_id
      AND workspace_id = v_workspace_id
      AND (locked_by_device_id IS NULL OR locked_by_device_id = p_device_id)
    RETURNING id INTO v_bp_id;

    IF v_bp_id IS NULL THEN
        RETURN jsonb_build_object('success', false, 'error', 'Browser profile not found or locked by another device');
    END IF;

    RETURN jsonb_build_object('success', true, 'id', v_bp_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.upsert_browser_profile(
    p_profile_id UUID,
    p_device_id UUID,
    p_device_token TEXT,
    p_name TEXT,
    p_fingerprint_seed BIGINT DEFAULT NULL,
    p_screen_width INT DEFAULT 1920,
    p_screen_height INT DEFAULT 1080,
    p_device_pixel_ratio DOUBLE PRECISION DEFAULT 1.0,
    p_os_platform TEXT DEFAULT 'windows',
    p_cpu_cores INT DEFAULT 8,
    p_ram_gb INT DEFAULT 16,
    p_proxy TEXT DEFAULT NULL,
    p_timezone TEXT DEFAULT NULL,
    p_locale TEXT DEFAULT NULL,
    p_storage_path TEXT DEFAULT NULL,
    p_storage_size_bytes BIGINT DEFAULT 0,
    p_storage_hash TEXT DEFAULT NULL,
    p_cookies_count INT DEFAULT 0,
    p_metadata JSONB DEFAULT '{}'::jsonb
)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = operon, pg_temp AS $$
DECLARE
    v_workspace_id UUID;
    v_id UUID;
BEGIN
    v_workspace_id := operon._verify_device(p_device_id, p_device_token);

    INSERT INTO operon.browser_profiles (
        id, workspace_id, name, fingerprint_seed, screen_width, screen_height,
        device_pixel_ratio, os_platform, cpu_cores, ram_gb, proxy, timezone, locale,
        storage_path, storage_size_bytes, storage_hash, cookies_count, metadata
    ) VALUES (
        COALESCE(p_profile_id, gen_random_uuid()), v_workspace_id, p_name, p_fingerprint_seed,
        p_screen_width, p_screen_height, p_device_pixel_ratio, p_os_platform, p_cpu_cores, p_ram_gb,
        p_proxy, p_timezone, p_locale, p_storage_path, COALESCE(p_storage_size_bytes, 0),
        p_storage_hash, COALESCE(p_cookies_count, 0), COALESCE(p_metadata, '{}'::jsonb)
    )
    ON CONFLICT (id) DO UPDATE SET
        name               = EXCLUDED.name,
        fingerprint_seed   = COALESCE(EXCLUDED.fingerprint_seed, operon.browser_profiles.fingerprint_seed),
        screen_width       = COALESCE(EXCLUDED.screen_width, operon.browser_profiles.screen_width),
        screen_height      = COALESCE(EXCLUDED.screen_height, operon.browser_profiles.screen_height),
        device_pixel_ratio = COALESCE(EXCLUDED.device_pixel_ratio, operon.browser_profiles.device_pixel_ratio),
        os_platform        = COALESCE(EXCLUDED.os_platform, operon.browser_profiles.os_platform),
        cpu_cores          = COALESCE(EXCLUDED.cpu_cores, operon.browser_profiles.cpu_cores),
        ram_gb             = COALESCE(EXCLUDED.ram_gb, operon.browser_profiles.ram_gb),
        proxy              = COALESCE(EXCLUDED.proxy, operon.browser_profiles.proxy),
        timezone           = COALESCE(EXCLUDED.timezone, operon.browser_profiles.timezone),
        locale             = COALESCE(EXCLUDED.locale, operon.browser_profiles.locale),
        storage_path       = COALESCE(EXCLUDED.storage_path, operon.browser_profiles.storage_path),
        storage_size_bytes = COALESCE(EXCLUDED.storage_size_bytes, operon.browser_profiles.storage_size_bytes),
        storage_hash       = COALESCE(EXCLUDED.storage_hash, operon.browser_profiles.storage_hash),
        cookies_count      = COALESCE(EXCLUDED.cookies_count, operon.browser_profiles.cookies_count),
        metadata           = COALESCE(EXCLUDED.metadata, operon.browser_profiles.metadata)
    WHERE operon.browser_profiles.workspace_id = v_workspace_id
    RETURNING id INTO v_id;

    RETURN jsonb_build_object('success', true, 'id', v_id);
END;
$$;

CREATE OR REPLACE FUNCTION public.force_unlock_browser(p_browser_id UUID)
RETURNS BOOLEAN
LANGUAGE plpgsql SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_id UUID;
BEGIN
    UPDATE operon.browser_profiles bp
    SET locked_by_device_id = NULL,
        locked_at           = NULL,
        is_locked           = false,
        status              = 'idle'
    WHERE bp.id = p_browser_id
      AND public.has_workspace_permission(bp.workspace_id, 'operon:browser_profiles:manage')
    RETURNING bp.id INTO v_id;

    RETURN v_id IS NOT NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public.soft_delete_browser_profile(p_browser_id UUID)
RETURNS BOOLEAN
LANGUAGE plpgsql SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_id UUID;
BEGIN
    UPDATE operon.browser_profiles bp
    SET deleted_at = timezone('utc'::text, now()),
        status     = 'idle'
    WHERE bp.id = p_browser_id
      AND bp.deleted_at IS NULL
      AND bp.is_locked = false
      AND public.has_workspace_permission(bp.workspace_id, 'operon:browser_profiles:manage')
    RETURNING bp.id INTO v_id;

    RETURN v_id IS NOT NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public.restore_browser_profile(p_browser_id UUID)
RETURNS BOOLEAN
LANGUAGE plpgsql SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_id UUID;
BEGIN
    UPDATE operon.browser_profiles bp
    SET deleted_at = NULL
    WHERE bp.id = p_browser_id
      AND bp.deleted_at IS NOT NULL
      AND public.has_workspace_permission(bp.workspace_id, 'operon:browser_profiles:manage')
    RETURNING bp.id INTO v_id;

    RETURN v_id IS NOT NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public.purge_browser_profile(p_browser_id UUID)
RETURNS BOOLEAN
LANGUAGE plpgsql SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_id UUID;
BEGIN
    DELETE FROM operon.browser_profiles bp
    WHERE bp.id = p_browser_id
      AND bp.is_locked = false
      AND public.has_workspace_permission(bp.workspace_id, 'operon:browser_profiles:manage')
    RETURNING bp.id INTO v_id;

    RETURN v_id IS NOT NULL;
END;
$$;

-- ----------------------------------------------------------------------------
-- 8. Public Workflow Store RPCs (SECURITY INVOKER -> user JWT + RLS enforced)
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.workflow_list(p_search TEXT DEFAULT NULL)
RETURNS TABLE (
    id UUID,
    name VARCHAR(128),
    description TEXT,
    version VARCHAR(32),
    status VARCHAR(32),
    graph_data JSONB,
    settings JSONB,
    updated_at TIMESTAMPTZ
)
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
    SELECT w.id, w.name, w.description, w.version, w.status, w.graph_data, w.settings, w.updated_at
    FROM operon.workflows w
    WHERE w.deleted_at IS NULL
      AND (p_search IS NULL OR w.name ILIKE '%' || p_search || '%' OR COALESCE(w.description, '') ILIKE '%' || p_search || '%')
    ORDER BY w.updated_at DESC;
$$;

CREATE OR REPLACE FUNCTION public.workflow_get(p_target TEXT)
RETURNS TABLE (
    id UUID,
    name VARCHAR(128),
    description TEXT,
    version VARCHAR(32),
    status VARCHAR(32),
    graph_data JSONB,
    settings JSONB,
    updated_at TIMESTAMPTZ
)
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
    SELECT w.id, w.name, w.description, w.version, w.status, w.graph_data, w.settings, w.updated_at
    FROM operon.workflows w
    WHERE w.deleted_at IS NULL
      AND (w.id = public.safe_cast_uuid(p_target) OR lower(w.name) = lower(btrim(p_target)))
    LIMIT 1;
$$;

CREATE OR REPLACE FUNCTION public.workflow_upsert(
    p_workspace UUID,
    p_target TEXT DEFAULT NULL,
    p_name TEXT DEFAULT NULL,
    p_description TEXT DEFAULT NULL,
    p_version TEXT DEFAULT '1.0.0',
    p_graph_data JSONB DEFAULT '{}'::jsonb,
    p_settings JSONB DEFAULT '{}'::jsonb
)
RETURNS TABLE (
    id UUID,
    name VARCHAR(128),
    description TEXT,
    version VARCHAR(32),
    status VARCHAR(32),
    graph_data JSONB,
    settings JSONB,
    updated_at TIMESTAMPTZ
)
LANGUAGE plpgsql SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_id UUID;
BEGIN
    IF p_target IS NOT NULL AND btrim(p_target) <> '' THEN
        SELECT w.id INTO v_id
        FROM operon.workflows w
        WHERE w.workspace_id = p_workspace
          AND w.deleted_at IS NULL
          AND (w.id = public.safe_cast_uuid(p_target) OR lower(w.name) = lower(btrim(p_target)))
        LIMIT 1;
    END IF;

    IF v_id IS NULL THEN
        INSERT INTO operon.workflows (workspace_id, name, description, version, graph_data, settings, created_by)
        VALUES (p_workspace, COALESCE(p_name, 'Untitled Workflow'), p_description, COALESCE(p_version, '1.0.0'), COALESCE(p_graph_data, '{}'::jsonb), COALESCE(p_settings, '{}'::jsonb), auth.uid())
        RETURNING operon.workflows.id INTO v_id;
    ELSE
        UPDATE operon.workflows
        SET name        = COALESCE(p_name, operon.workflows.name),
            description = COALESCE(p_description, operon.workflows.description),
            version     = COALESCE(p_version, operon.workflows.version),
            graph_data  = COALESCE(p_graph_data, operon.workflows.graph_data),
            settings    = COALESCE(p_settings, operon.workflows.settings)
        WHERE operon.workflows.id = v_id AND operon.workflows.workspace_id = p_workspace;
    END IF;

    RETURN QUERY
    SELECT w.id, w.name, w.description, w.version, w.status, w.graph_data, w.settings, w.updated_at
    FROM operon.workflows w
    WHERE w.id = v_id;
END;
$$;

CREATE OR REPLACE FUNCTION public.workflow_delete(p_target TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql SECURITY INVOKER SET search_path = operon, public, pg_temp AS $$
DECLARE
    v_id UUID;
BEGIN
    UPDATE operon.workflows w
    SET deleted_at = timezone('utc'::text, now())
    WHERE w.deleted_at IS NULL
      AND (w.id = public.safe_cast_uuid(p_target) OR lower(w.name) = lower(btrim(p_target)))
    RETURNING w.id INTO v_id;

    RETURN v_id IS NOT NULL;
END;
$$;

-- ----------------------------------------------------------------------------
-- 9. Grants, Permissions & Plugin Registration
-- ----------------------------------------------------------------------------
GRANT EXECUTE ON FUNCTION public.enroll_device(TEXT, TEXT, TEXT, INT, BIGINT, JSONB, JSONB, TEXT) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.heartbeat(UUID, TEXT, INT, JSONB) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.report_browser_inventory(UUID, TEXT, JSONB) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.list_browsers(UUID, TEXT) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.acquire_browser(UUID, UUID, TEXT) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.release_browser(UUID, UUID, TEXT, TEXT, BIGINT, TEXT, INT, JSONB) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.upsert_browser_profile(UUID, UUID, TEXT, TEXT, BIGINT, INT, INT, DOUBLE PRECISION, TEXT, INT, INT, TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, INT, JSONB) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.force_unlock_browser(UUID) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.soft_delete_browser_profile(UUID) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.restore_browser_profile(UUID) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.purge_browser_profile(UUID) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.workflow_list(TEXT) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.workflow_get(TEXT) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.workflow_upsert(UUID, TEXT, TEXT, TEXT, TEXT, JSONB, JSONB) TO authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.workflow_delete(TEXT) TO authenticated, service_role;

INSERT INTO public.permissions (id, module, description) VALUES
    ('operon:workflows:read',         'operon', 'View workflow graphs and definitions'),
    ('operon:workflows:manage',       'operon', 'Create, update, and delete workflow DAGs'),
    ('operon:jobs:read',              'operon', 'View execution jobs and step logs'),
    ('operon:jobs:run',               'operon', 'Trigger and cancel workflow execution jobs'),
    ('operon:devices:read',           'operon', 'View connected worker daemon nodes and telemetry'),
    ('operon:devices:manage',         'operon', 'Enroll, configure, or drain daemon nodes'),
    ('operon:browser_profiles:read',  'operon', 'View antidetect browser profiles and sessions'),
    ('operon:browser_profiles:manage','operon', 'Create, launch, and manage browser profiles'),
    ('operon:proxies:read',           'operon', 'View proxy pool configurations'),
    ('operon:proxies:manage',         'operon', 'Add, update, and test network proxies')
ON CONFLICT (id) DO UPDATE SET description = EXCLUDED.description, module = EXCLUDED.module;

INSERT INTO public.role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM public.roles r
CROSS JOIN (VALUES
    ('operon:workflows:read'), ('operon:workflows:manage'),
    ('operon:jobs:read'), ('operon:jobs:run'),
    ('operon:devices:read'), ('operon:devices:manage'),
    ('operon:browser_profiles:read'), ('operon:browser_profiles:manage'),
    ('operon:proxies:read'), ('operon:proxies:manage')
) AS p(id)
WHERE r.workspace_id IS NULL AND r.name IN ('owner', 'admin')
ON CONFLICT (role_id, permission_id) DO NOTHING;

INSERT INTO public.role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM public.roles r
CROSS JOIN (VALUES
    ('operon:workflows:read'), ('operon:jobs:read'), ('operon:jobs:run'),
    ('operon:devices:read'), ('operon:browser_profiles:read'), ('operon:proxies:read')
) AS p(id)
WHERE r.workspace_id IS NULL AND r.name = 'member'
ON CONFLICT (role_id, permission_id) DO NOTHING;

SELECT public.register_plugin(
    'operon',
    'Operon Core Browser Engine',
    '1.0.0',
    'operon',
    ARRAY['identity']::TEXT[],
    'Unified Antidetect Browser Profiles, Compute Daemon Nodes & CDP Sandbox Runtime',
    TRUE,
    '{"protocol": "operon.browser.v1"}'::jsonb
);

-- ----------------------------------------------------------------------------
-- 10. Private Storage Bucket: browser-profiles (<workspace_id>/<profile_id>.tar.zst)
-- ----------------------------------------------------------------------------
INSERT INTO storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
VALUES (
    'browser-profiles',
    'browser-profiles',
    false,
    536870912,
    ARRAY['application/zstd', 'application/octet-stream']
)
ON CONFLICT (id) DO UPDATE
SET public = EXCLUDED.public,
    file_size_limit = EXCLUDED.file_size_limit,
    allowed_mime_types = EXCLUDED.allowed_mime_types;

DROP POLICY IF EXISTS "Workspace members read browser snapshots" ON storage.objects;
CREATE POLICY "Workspace members read browser snapshots" ON storage.objects
    FOR SELECT TO authenticated
    USING (
        bucket_id = 'browser-profiles'
        AND public.is_workspace_member(public.safe_cast_uuid((storage.foldername(name))[1]))
    );

DROP POLICY IF EXISTS "Workspace managers write browser snapshots" ON storage.objects;
CREATE POLICY "Workspace managers write browser snapshots" ON storage.objects
    FOR INSERT TO authenticated
    WITH CHECK (
        bucket_id = 'browser-profiles'
        AND public.has_workspace_permission(
            public.safe_cast_uuid((storage.foldername(name))[1]),
            'operon:browser_profiles:manage'
        )
    );

DROP POLICY IF EXISTS "Workspace managers update browser snapshots" ON storage.objects;
CREATE POLICY "Workspace managers update browser snapshots" ON storage.objects
    FOR UPDATE TO authenticated
    USING (
        bucket_id = 'browser-profiles'
        AND public.has_workspace_permission(
            public.safe_cast_uuid((storage.foldername(name))[1]),
            'operon:browser_profiles:manage'
        )
    );

DROP POLICY IF EXISTS "Workspace managers delete browser snapshots" ON storage.objects;
CREATE POLICY "Workspace managers delete browser snapshots" ON storage.objects
    FOR DELETE TO authenticated
    USING (
        bucket_id = 'browser-profiles'
        AND public.has_workspace_permission(
            public.safe_cast_uuid((storage.foldername(name))[1]),
            'operon:browser_profiles:manage'
        )
    );
