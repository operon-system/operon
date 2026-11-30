-- ============================================================================
-- MIGRATION 001: CORE IDENTITY, WORKSPACES, RBAC & ENTITLEMENTS
-- Version: 20261101000001
-- Contract: ADR-0003 (canonical `workspace` domain) & CONSTRAINTS.md
-- ============================================================================

CREATE EXTENSION IF NOT EXISTS "uuid-ossp";
CREATE EXTENSION IF NOT EXISTS "pgcrypto";

-- ----------------------------------------------------------------------------
-- 1. Core Enums
-- ----------------------------------------------------------------------------
DO $$ BEGIN
    CREATE TYPE public.workspace_status AS ENUM ('active', 'suspended', 'archived');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.membership_status AS ENUM ('active', 'suspended');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.invitation_status AS ENUM ('pending', 'accepted', 'revoked', 'expired');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

DO $$ BEGIN
    CREATE TYPE public.plugin_status AS ENUM ('installed', 'disabled', 'uninstalled');
EXCEPTION WHEN duplicate_object THEN NULL; END $$;

-- ----------------------------------------------------------------------------
-- 2. Core Tables (public schema)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.profiles (
    id UUID PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    full_name TEXT,
    avatar_url TEXT,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS public.workspaces (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    slug VARCHAR(63) NOT NULL UNIQUE,
    name VARCHAR(255) NOT NULL,
    avatar_url TEXT,
    status public.workspace_status NOT NULL DEFAULT 'active',
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_by UUID REFERENCES public.profiles(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS public.roles (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID REFERENCES public.workspaces(id) ON DELETE CASCADE, -- NULL = System Role
    name VARCHAR(64) NOT NULL,
    display_name VARCHAR(100) NOT NULL,
    description TEXT,
    is_system BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_roles_system_name_unique
    ON public.roles (name) WHERE workspace_id IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS idx_roles_workspace_name_unique
    ON public.roles (workspace_id, name) WHERE workspace_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS public.permissions (
    id VARCHAR(64) PRIMARY KEY,
    module VARCHAR(50) NOT NULL,
    description TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS public.role_permissions (
    role_id UUID NOT NULL REFERENCES public.roles(id) ON DELETE CASCADE,
    permission_id VARCHAR(64) NOT NULL REFERENCES public.permissions(id) ON DELETE CASCADE,
    granted_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    PRIMARY KEY (role_id, permission_id)
);

CREATE TABLE IF NOT EXISTS public.workspace_members (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES public.profiles(id) ON DELETE CASCADE,
    status public.membership_status NOT NULL DEFAULT 'active',
    joined_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    CONSTRAINT uq_workspace_user UNIQUE (workspace_id, user_id)
);

CREATE TABLE IF NOT EXISTS public.member_roles (
    member_id UUID NOT NULL REFERENCES public.workspace_members(id) ON DELETE CASCADE,
    role_id UUID NOT NULL REFERENCES public.roles(id) ON DELETE RESTRICT,
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    assigned_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    PRIMARY KEY (member_id, role_id)
);

CREATE TABLE IF NOT EXISTS public.workspace_invitations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    email VARCHAR(255) NOT NULL,
    role_id UUID NOT NULL REFERENCES public.roles(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    invited_by UUID NOT NULL REFERENCES public.profiles(id) ON DELETE CASCADE,
    status public.invitation_status NOT NULL DEFAULT 'pending',
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS public.audit_logs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    workspace_id UUID NOT NULL REFERENCES public.workspaces(id) ON DELETE CASCADE,
    actor_id UUID REFERENCES public.profiles(id) ON DELETE SET NULL,
    action TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    old_values JSONB,
    new_values JSONB,
    ip_address INET,
    user_agent TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

CREATE TABLE IF NOT EXISTS public.system_plugins (
    id VARCHAR(64) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    version VARCHAR(32) NOT NULL DEFAULT '1.0.0',
    schema_name VARCHAR(64) NOT NULL UNIQUE,
    status public.plugin_status NOT NULL DEFAULT 'installed',
    is_system BOOLEAN NOT NULL DEFAULT false,
    dependencies TEXT[] NOT NULL DEFAULT '{}',
    description TEXT,
    installed_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    installed_by UUID REFERENCES public.profiles(id) ON DELETE SET NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb
);

CREATE TABLE IF NOT EXISTS public.user_entitlements (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    app_code TEXT NOT NULL,
    tier TEXT NOT NULL DEFAULT 'standard',
    license_key TEXT,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    expires_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now()),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT timezone('utc'::text, now())
);

-- ----------------------------------------------------------------------------
-- 3. Indexes
-- ----------------------------------------------------------------------------
CREATE INDEX IF NOT EXISTS idx_profiles_email ON public.profiles(email);
CREATE INDEX IF NOT EXISTS idx_workspaces_status ON public.workspaces(status);
CREATE INDEX IF NOT EXISTS idx_workspaces_created_by ON public.workspaces(created_by);
CREATE INDEX IF NOT EXISTS idx_roles_workspace_id ON public.roles(workspace_id);
CREATE INDEX IF NOT EXISTS idx_workspace_members_user_status ON public.workspace_members(user_id, status);
CREATE INDEX IF NOT EXISTS idx_workspace_members_workspace_user ON public.workspace_members(workspace_id, user_id);
CREATE INDEX IF NOT EXISTS idx_member_roles_role_id ON public.member_roles(role_id);
CREATE INDEX IF NOT EXISTS idx_member_roles_workspace_id ON public.member_roles(workspace_id);
CREATE INDEX IF NOT EXISTS idx_invitations_workspace_status ON public.workspace_invitations(workspace_id, status);
CREATE INDEX IF NOT EXISTS idx_invitations_email ON public.workspace_invitations(email);
CREATE INDEX IF NOT EXISTS idx_audit_logs_workspace_time ON public.audit_logs(workspace_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_audit_logs_created_brin ON public.audit_logs USING brin(created_at);
CREATE INDEX IF NOT EXISTS idx_system_plugins_status ON public.system_plugins(status);
CREATE INDEX IF NOT EXISTS idx_user_entitlements_lookup ON public.user_entitlements(user_id, app_code);

-- ----------------------------------------------------------------------------
-- 4. Security Definer Authorization Helpers
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.safe_cast_uuid(val TEXT)
RETURNS UUID
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
BEGIN
    RETURN val::uuid;
EXCEPTION WHEN invalid_text_representation THEN
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public.is_platform_admin()
RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
    SELECT COALESCE(auth.jwt() -> 'app_metadata' ->> 'platform_role', '') = 'superadmin';
$$;

CREATE OR REPLACE FUNCTION public.get_user_workspace_ids()
RETURNS SETOF UUID
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
    SELECT w.id
    FROM public.workspaces w
    WHERE public.is_platform_admin()
    UNION
    SELECT wm.workspace_id
    FROM public.workspace_members wm
    WHERE wm.user_id = (SELECT auth.uid())
      AND wm.status = 'active';
$$;

CREATE OR REPLACE FUNCTION public.is_workspace_member(_workspace_id UUID)
RETURNS BOOLEAN
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_jwt_workspace TEXT;
    v_workspaces JSONB;
BEGIN
    IF public.is_platform_admin() THEN
        RETURN true;
    END IF;

    v_jwt_workspace := auth.jwt() -> 'app_metadata' ->> 'workspace_id';
    IF v_jwt_workspace IS NOT NULL AND v_jwt_workspace = _workspace_id::text THEN
        RETURN true;
    END IF;

    v_workspaces := auth.jwt() -> 'app_metadata' -> 'workspaces';
    IF v_workspaces IS NOT NULL AND EXISTS (
        SELECT 1 FROM jsonb_array_elements(v_workspaces) elem
        WHERE elem ->> 'workspace_id' = _workspace_id::text
    ) THEN
        RETURN true;
    END IF;

    RETURN EXISTS (
        SELECT 1 FROM public.workspace_members wm
        WHERE wm.workspace_id = _workspace_id
          AND wm.user_id = (SELECT auth.uid())
          AND wm.status = 'active'
    );
END;
$$;

CREATE OR REPLACE FUNCTION public.has_workspace_permission(
    _workspace_id UUID,
    _permission_id VARCHAR(64)
)
RETURNS BOOLEAN
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_jwt_workspace TEXT;
    v_jwt_perms JSONB;
BEGIN
    IF public.is_platform_admin() THEN
        RETURN true;
    END IF;

    v_jwt_workspace := auth.jwt() -> 'app_metadata' ->> 'workspace_id';
    IF v_jwt_workspace IS NOT NULL AND v_jwt_workspace = _workspace_id::text THEN
        v_jwt_perms := auth.jwt() -> 'app_metadata' -> 'permissions';
        IF v_jwt_perms IS NOT NULL THEN
            RETURN v_jwt_perms ? _permission_id;
        END IF;
    END IF;

    RETURN EXISTS (
        SELECT 1
        FROM public.workspace_members wm
        JOIN public.member_roles mr ON mr.member_id = wm.id
        JOIN public.role_permissions rp ON rp.role_id = mr.role_id
        WHERE wm.workspace_id = _workspace_id
          AND wm.user_id = (SELECT auth.uid())
          AND wm.status = 'active'
          AND rp.permission_id = _permission_id
    );
END;
$$;

CREATE OR REPLACE FUNCTION public.is_workspace_admin(_workspace_id UUID)
RETURNS BOOLEAN
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_jwt_workspace TEXT;
    v_jwt_roles JSONB;
BEGIN
    IF public.is_platform_admin() THEN
        RETURN true;
    END IF;

    v_jwt_workspace := auth.jwt() -> 'app_metadata' ->> 'workspace_id';
    IF v_jwt_workspace IS NOT NULL AND v_jwt_workspace = _workspace_id::text THEN
        v_jwt_roles := auth.jwt() -> 'app_metadata' -> 'roles';
        IF v_jwt_roles IS NOT NULL THEN
            RETURN (v_jwt_roles ? 'owner') OR (v_jwt_roles ? 'admin');
        END IF;
    END IF;

    RETURN EXISTS (
        SELECT 1
        FROM public.workspace_members wm
        JOIN public.member_roles mr ON mr.member_id = wm.id
        JOIN public.roles r ON r.id = mr.role_id
        WHERE wm.workspace_id = _workspace_id
          AND wm.user_id = (SELECT auth.uid())
          AND wm.status = 'active'
          AND r.name IN ('owner', 'admin')
    );
END;
$$;

-- Custom Access Token Hook (GoTrue)
CREATE OR REPLACE FUNCTION public.custom_access_token_hook(event JSONB)
RETURNS JSONB
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    claims JSONB;
    user_workspaces JSONB;
    primary_workspace_id UUID;
    user_permissions JSONB;
    user_roles JSONB;
BEGIN
    IF event ->> 'user_id' IS NULL OR event -> 'claims' IS NULL THEN
        RETURN event;
    END IF;

    SELECT wm.workspace_id INTO primary_workspace_id
    FROM public.workspace_members wm
    WHERE wm.user_id = (event ->> 'user_id')::uuid
      AND wm.status = 'active'
    ORDER BY wm.joined_at ASC
    LIMIT 1;

    SELECT COALESCE(jsonb_agg(DISTINCT rp.permission_id), '[]'::jsonb)
    INTO user_permissions
    FROM (
        SELECT rp.permission_id
        FROM public.workspace_members wm
        JOIN public.member_roles mr ON mr.member_id = wm.id
        JOIN public.role_permissions rp ON rp.role_id = mr.role_id
        WHERE wm.user_id = (event ->> 'user_id')::uuid
          AND wm.workspace_id = primary_workspace_id
          AND wm.status = 'active'
        LIMIT 30
    ) rp;

    SELECT COALESCE(jsonb_agg(DISTINCT r.name), '[]'::jsonb)
    INTO user_roles
    FROM public.workspace_members wm
    JOIN public.member_roles mr ON mr.member_id = wm.id
    JOIN public.roles r ON r.id = mr.role_id
    WHERE wm.user_id = (event ->> 'user_id')::uuid
      AND wm.workspace_id = primary_workspace_id
      AND wm.status = 'active';

    SELECT COALESCE(
        jsonb_agg(
            jsonb_build_object(
                'workspace_id', wm.workspace_id,
                'roles', (
                    SELECT jsonb_agg(r.name)
                    FROM public.member_roles mr
                    JOIN public.roles r ON r.id = mr.role_id
                    WHERE mr.member_id = wm.id
                )
            )
        ),
        '[]'::jsonb
    )
    INTO user_workspaces
    FROM (
        SELECT wm.id, wm.workspace_id
        FROM public.workspace_members wm
        WHERE wm.user_id = (event ->> 'user_id')::uuid
          AND wm.status = 'active'
        ORDER BY wm.joined_at ASC
        LIMIT 25
    ) wm;

    claims := event -> 'claims';
    IF primary_workspace_id IS NOT NULL THEN
        claims := jsonb_set(claims, '{app_metadata,workspace_id}', to_jsonb(primary_workspace_id));
        claims := jsonb_set(claims, '{app_metadata,roles}', user_roles);
        claims := jsonb_set(claims, '{app_metadata,permissions}', user_permissions);
    END IF;
    claims := jsonb_set(claims, '{app_metadata,workspaces}', user_workspaces);
    RETURN jsonb_set(event, '{claims}', claims);
END;
$$;

GRANT USAGE ON SCHEMA public TO supabase_auth_admin;
GRANT EXECUTE ON FUNCTION public.custom_access_token_hook(JSONB) TO supabase_auth_admin;
REVOKE EXECUTE ON FUNCTION public.custom_access_token_hook(JSONB) FROM authenticated, anon, public;

-- ----------------------------------------------------------------------------
-- 5. Plugin Registry & Lifecycle Triggers
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.register_plugin(
    p_id VARCHAR(64),
    p_name VARCHAR(128),
    p_version VARCHAR(32),
    p_schema_name VARCHAR(64),
    p_dependencies TEXT[] DEFAULT '{}',
    p_description TEXT DEFAULT NULL,
    p_is_system BOOLEAN DEFAULT false,
    p_metadata JSONB DEFAULT '{}'::jsonb
)
RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    INSERT INTO public.system_plugins (
        id, name, version, schema_name, status, is_system, dependencies, description, installed_by, metadata, installed_at
    ) VALUES (
        p_id, p_name, p_version, p_schema_name, 'installed', p_is_system, p_dependencies, p_description, auth.uid(), p_metadata, timezone('utc'::text, now())
    )
    ON CONFLICT (id) DO UPDATE SET
        name = EXCLUDED.name,
        version = EXCLUDED.version,
        schema_name = EXCLUDED.schema_name,
        status = 'installed',
        is_system = EXCLUDED.is_system,
        dependencies = EXCLUDED.dependencies,
        description = EXCLUDED.description,
        metadata = EXCLUDED.metadata,
        installed_at = timezone('utc'::text, now());
END;
$$;

CREATE OR REPLACE FUNCTION public.handle_updated_at()
RETURNS TRIGGER
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
    NEW.updated_at = timezone('utc'::text, now());
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS set_profiles_updated_at ON public.profiles;
CREATE TRIGGER set_profiles_updated_at BEFORE UPDATE ON public.profiles FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

DROP TRIGGER IF EXISTS set_workspaces_updated_at ON public.workspaces;
CREATE TRIGGER set_workspaces_updated_at BEFORE UPDATE ON public.workspaces FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

DROP TRIGGER IF EXISTS set_roles_updated_at ON public.roles;
CREATE TRIGGER set_roles_updated_at BEFORE UPDATE ON public.roles FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

DROP TRIGGER IF EXISTS set_workspace_members_updated_at ON public.workspace_members;
CREATE TRIGGER set_workspace_members_updated_at BEFORE UPDATE ON public.workspace_members FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

DROP TRIGGER IF EXISTS set_user_entitlements_updated_at ON public.user_entitlements;
CREATE TRIGGER set_user_entitlements_updated_at BEFORE UPDATE ON public.user_entitlements FOR EACH ROW EXECUTE FUNCTION public.handle_updated_at();

CREATE OR REPLACE FUNCTION public.handle_new_user()
RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_full_name TEXT;
    v_workspace_name TEXT;
    v_slug TEXT;
    v_avatar_url TEXT;
BEGIN
    v_full_name := COALESCE(NEW.raw_user_meta_data ->> 'full_name', NEW.raw_user_meta_data ->> 'name', '');
    v_avatar_url := COALESCE(NEW.raw_user_meta_data ->> 'avatar_url', '');

    INSERT INTO public.profiles (id, email, full_name, avatar_url)
    VALUES (NEW.id, NEW.email, v_full_name, v_avatar_url)
    ON CONFLICT (id) DO UPDATE SET
        email = EXCLUDED.email,
        full_name = CASE WHEN EXCLUDED.full_name <> '' THEN EXCLUDED.full_name ELSE public.profiles.full_name END,
        avatar_url = CASE WHEN EXCLUDED.avatar_url <> '' THEN EXCLUDED.avatar_url ELSE public.profiles.avatar_url END;

    IF NOT EXISTS (
        SELECT 1 FROM public.workspace_members wm
        JOIN public.member_roles mr ON mr.member_id = wm.id
        JOIN public.roles r ON r.id = mr.role_id
        WHERE wm.user_id = NEW.id AND r.name = 'owner'
    ) THEN
        v_workspace_name := CASE
            WHEN v_full_name <> '' THEN v_full_name || '''s Workspace'
            WHEN NEW.email IS NOT NULL AND NEW.email <> '' THEN split_part(NEW.email, '@', 1) || '''s Workspace'
            ELSE 'Personal Workspace'
        END;

        v_slug := lower(regexp_replace(COALESCE(NULLIF(split_part(NEW.email, '@', 1), ''), 'user'), '[^a-zA-Z0-9]', '', 'g'))
            || '-' || substr(md5(random()::text || clock_timestamp()::text), 1, 6);

        INSERT INTO public.workspaces (name, slug, created_by, status)
        VALUES (v_workspace_name, v_slug, NEW.id, 'active');
    END IF;

    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS on_auth_user_created ON auth.users;
CREATE TRIGGER on_auth_user_created
    AFTER INSERT ON auth.users
    FOR EACH ROW EXECUTE FUNCTION public.handle_new_user();

CREATE OR REPLACE FUNCTION public.handle_new_workspace_owner()
RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    owner_role_id UUID;
    new_member_id UUID;
BEGIN
    IF NEW.created_by IS NOT NULL THEN
        SELECT id INTO owner_role_id
        FROM public.roles
        WHERE workspace_id IS NULL AND name = 'owner'
        LIMIT 1;

        INSERT INTO public.workspace_members (workspace_id, user_id, status)
        VALUES (NEW.id, NEW.created_by, 'active')
        ON CONFLICT (workspace_id, user_id) DO UPDATE SET status = 'active'
        RETURNING id INTO new_member_id;

        IF owner_role_id IS NOT NULL AND new_member_id IS NOT NULL THEN
            INSERT INTO public.member_roles (member_id, role_id, workspace_id)
            VALUES (new_member_id, owner_role_id, NEW.id)
            ON CONFLICT (member_id, role_id) DO NOTHING;
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS on_workspace_created_assign_owner ON public.workspaces;
CREATE TRIGGER on_workspace_created_assign_owner
    AFTER INSERT ON public.workspaces
    FOR EACH ROW EXECUTE FUNCTION public.handle_new_workspace_owner();

CREATE OR REPLACE FUNCTION public.accept_invitation(p_token TEXT)
RETURNS JSONB
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_user_id UUID;
    v_user_email TEXT;
    v_invitation RECORD;
    v_member_id UUID;
    v_token_hash TEXT;
BEGIN
    v_user_id := auth.uid();
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'Authentication required to accept invitation';
    END IF;

    SELECT email INTO v_user_email FROM auth.users WHERE id = v_user_id;
    v_token_hash := pg_catalog.encode(extensions.digest(p_token, 'sha256'), 'hex');

    SELECT * INTO v_invitation
    FROM public.workspace_invitations
    WHERE (token_hash = v_token_hash OR token_hash = p_token)
      AND status = 'pending'
      AND expires_at > timezone('utc'::text, now())
      AND lower(trim(email)) = lower(trim(v_user_email))
    FOR UPDATE;

    IF v_invitation.id IS NULL THEN
        RAISE EXCEPTION 'Invalid, expired, or unauthorized invitation token';
    END IF;

    PERFORM set_config('app.invitation_acceptance', 'true', true);

    INSERT INTO public.workspace_members (workspace_id, user_id, status)
    VALUES (v_invitation.workspace_id, v_user_id, 'active')
    ON CONFLICT (workspace_id, user_id) DO UPDATE SET status = 'active', updated_at = timezone('utc'::text, now())
    RETURNING id INTO v_member_id;

    IF v_invitation.role_id IS NOT NULL THEN
        INSERT INTO public.member_roles (member_id, role_id, workspace_id)
        VALUES (v_member_id, v_invitation.role_id, v_invitation.workspace_id)
        ON CONFLICT (member_id, role_id) DO NOTHING;
    END IF;

    UPDATE public.workspace_invitations SET status = 'accepted' WHERE id = v_invitation.id;

    RETURN jsonb_build_object(
        'success', true,
        'workspace_id', v_invitation.workspace_id,
        'member_id', v_member_id,
        'role_id', v_invitation.role_id
    );
END;
$$;

CREATE OR REPLACE FUNCTION public.enforce_rbac_owner_guards()
RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_owner_role_id UUID;
    v_caller_is_owner BOOLEAN;
    v_remaining_owners INT;
    v_target_is_owner BOOLEAN;
    v_is_initial_owner BOOLEAN := false;
    v_is_invitation BOOLEAN := false;
BEGIN
    SELECT id INTO v_owner_role_id FROM public.roles WHERE workspace_id IS NULL AND name = 'owner' LIMIT 1;

    IF TG_OP = 'INSERT' AND NEW.workspace_id IS NOT NULL THEN
        v_is_initial_owner := EXISTS (
            SELECT 1 FROM public.workspaces w
            WHERE w.id = NEW.workspace_id
              AND w.created_by = auth.uid()
              AND NOT EXISTS (
                  SELECT 1 FROM public.member_roles mr
                  WHERE mr.workspace_id = NEW.workspace_id AND mr.role_id = v_owner_role_id
              )
        );
    END IF;

    v_is_invitation := (COALESCE(current_setting('app.invitation_acceptance', true), 'false') = 'true');

    v_caller_is_owner := (
        (COALESCE(auth.jwt() ->> 'role', '') = 'service_role')
        OR (auth.uid() IS NULL)
        OR public.is_platform_admin()
        OR v_is_invitation
        OR v_is_initial_owner
        OR EXISTS (
            SELECT 1 FROM public.member_roles mr
            JOIN public.workspace_members wm ON wm.id = mr.member_id
            WHERE wm.workspace_id = COALESCE(NEW.workspace_id, OLD.workspace_id)
              AND wm.user_id = auth.uid()
              AND mr.role_id = v_owner_role_id
        )
    );

    IF TG_TABLE_NAME = 'member_roles' THEN
        IF TG_OP = 'INSERT' AND NEW.role_id = v_owner_role_id AND NOT COALESCE(v_caller_is_owner, false) THEN
            RAISE EXCEPTION 'Only an existing owner can grant the owner role.' USING ERRCODE = '42501';
        END IF;

        IF TG_OP = 'DELETE' AND OLD.role_id = v_owner_role_id THEN
            IF NOT EXISTS (SELECT 1 FROM public.workspaces WHERE id = OLD.workspace_id) THEN
                RETURN OLD;
            END IF;
            IF NOT COALESCE(v_caller_is_owner, false) THEN
                RAISE EXCEPTION 'Only an owner can revoke the owner role.' USING ERRCODE = '42501';
            END IF;
            SELECT count(1) INTO v_remaining_owners
            FROM public.member_roles
            WHERE workspace_id = OLD.workspace_id AND role_id = v_owner_role_id AND member_id <> OLD.member_id;
            IF v_remaining_owners = 0 THEN
                RAISE EXCEPTION 'Cannot remove the last owner of a workspace.' USING ERRCODE = '23514';
            END IF;
        END IF;
        RETURN COALESCE(NEW, OLD);
    ELSIF TG_TABLE_NAME = 'workspace_members' AND TG_OP = 'DELETE' THEN
        IF NOT EXISTS (SELECT 1 FROM public.workspaces WHERE id = OLD.workspace_id) THEN
            RETURN OLD;
        END IF;
        SELECT EXISTS (
            SELECT 1 FROM public.member_roles WHERE member_id = OLD.id AND role_id = v_owner_role_id
        ) INTO v_target_is_owner;
        IF v_target_is_owner THEN
            IF NOT COALESCE(v_caller_is_owner, false) THEN
                RAISE EXCEPTION 'Only an owner can remove an owner from a workspace.' USING ERRCODE = '42501';
            END IF;
            SELECT count(1) INTO v_remaining_owners
            FROM public.member_roles
            WHERE workspace_id = OLD.workspace_id AND role_id = v_owner_role_id AND member_id <> OLD.id;
            IF v_remaining_owners = 0 THEN
                RAISE EXCEPTION 'Cannot delete the last owner of a workspace.' USING ERRCODE = '23514';
            END IF;
        END IF;
        RETURN OLD;
    END IF;

    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trigger_guard_member_roles ON public.member_roles;
CREATE TRIGGER trigger_guard_member_roles
    BEFORE INSERT OR DELETE ON public.member_roles
    FOR EACH ROW EXECUTE FUNCTION public.enforce_rbac_owner_guards();

DROP TRIGGER IF EXISTS trigger_guard_workspace_members ON public.workspace_members;
CREATE TRIGGER trigger_guard_workspace_members
    BEFORE DELETE ON public.workspace_members
    FOR EACH ROW EXECUTE FUNCTION public.enforce_rbac_owner_guards();

CREATE OR REPLACE FUNCTION public.validate_member_role_assignment()
RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_member_workspace_id UUID;
    v_role_workspace_id UUID;
BEGIN
    SELECT workspace_id INTO v_member_workspace_id FROM public.workspace_members WHERE id = NEW.member_id;
    IF v_member_workspace_id IS NULL OR v_member_workspace_id <> NEW.workspace_id THEN
        RAISE EXCEPTION 'Cross-workspace member assignment blocked' USING ERRCODE = '23503';
    END IF;

    SELECT workspace_id INTO v_role_workspace_id FROM public.roles WHERE id = NEW.role_id;
    IF v_role_workspace_id IS NOT NULL AND v_role_workspace_id <> NEW.workspace_id THEN
        RAISE EXCEPTION 'Cross-workspace role assignment blocked' USING ERRCODE = '23503';
    END IF;

    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trigger_validate_member_role ON public.member_roles;
CREATE TRIGGER trigger_validate_member_role
    BEFORE INSERT OR UPDATE ON public.member_roles
    FOR EACH ROW EXECUTE FUNCTION public.validate_member_role_assignment();

CREATE OR REPLACE FUNCTION public.validate_workspace_invitation()
RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
    v_owner_role_id UUID;
    v_role_workspace_id UUID;
    v_caller_is_owner BOOLEAN;
BEGIN
    SELECT id INTO v_owner_role_id FROM public.roles WHERE workspace_id IS NULL AND name = 'owner' LIMIT 1;
    SELECT workspace_id INTO v_role_workspace_id FROM public.roles WHERE id = NEW.role_id;
    IF v_role_workspace_id IS NOT NULL AND v_role_workspace_id <> NEW.workspace_id THEN
        RAISE EXCEPTION 'Cross-workspace role blocked in invitation' USING ERRCODE = '23503';
    END IF;

    IF NEW.role_id = v_owner_role_id THEN
        v_caller_is_owner := (
            COALESCE(auth.jwt() ->> 'role', '') = 'service_role'
            OR auth.uid() IS NULL
            OR public.is_platform_admin()
            OR EXISTS (
                SELECT 1 FROM public.member_roles mr
                JOIN public.workspace_members wm ON wm.id = mr.member_id
                WHERE wm.workspace_id = NEW.workspace_id AND wm.user_id = auth.uid() AND mr.role_id = v_owner_role_id
            )
        );
        IF NOT COALESCE(v_caller_is_owner, false) THEN
            RAISE EXCEPTION 'Only an existing owner can invite an owner.' USING ERRCODE = '42501';
        END IF;
    END IF;

    IF TG_OP = 'INSERT' AND NEW.expires_at <= timezone('utc'::text, now()) THEN
        RAISE EXCEPTION 'expires_at must be in the future.' USING ERRCODE = '23514';
    END IF;

    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trigger_validate_invitation ON public.workspace_invitations;
CREATE TRIGGER trigger_validate_invitation
    BEFORE INSERT OR UPDATE ON public.workspace_invitations
    FOR EACH ROW EXECUTE FUNCTION public.validate_workspace_invitation();

CREATE OR REPLACE FUNCTION public.protect_profile_email()
RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
    IF NEW.email IS DISTINCT FROM OLD.email
       AND auth.uid() IS NOT NULL
       AND COALESCE(auth.jwt() ->> 'role', '') <> 'service_role' THEN
        NEW.email := OLD.email;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trigger_protect_profile_email ON public.profiles;
CREATE TRIGGER trigger_protect_profile_email
    BEFORE UPDATE ON public.profiles
    FOR EACH ROW EXECUTE FUNCTION public.protect_profile_email();

-- ----------------------------------------------------------------------------
-- 6. Row-Level Security Policies
-- ----------------------------------------------------------------------------
ALTER TABLE public.profiles ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.workspaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.permissions ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.role_permissions ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.workspace_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.member_roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.workspace_invitations ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.audit_logs ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.system_plugins ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.user_entitlements ENABLE ROW LEVEL SECURITY;

CREATE POLICY "Profiles readable by authenticated users"
    ON public.profiles FOR SELECT TO authenticated USING (true);
CREATE POLICY "Users update own profile"
    ON public.profiles FOR UPDATE TO authenticated
    USING ((SELECT auth.uid()) = id OR public.is_platform_admin())
    WITH CHECK ((SELECT auth.uid()) = id OR public.is_platform_admin());

CREATE POLICY "Users view member workspaces"
    ON public.workspaces FOR SELECT TO authenticated
    USING (id IN (SELECT public.get_user_workspace_ids()));
CREATE POLICY "Authenticated users create workspaces"
    ON public.workspaces FOR INSERT TO authenticated
    WITH CHECK ((SELECT auth.uid()) = created_by);
CREATE POLICY "Admins update workspaces"
    ON public.workspaces FOR UPDATE TO authenticated
    USING (public.has_workspace_permission(id, 'workspaces:update'))
    WITH CHECK (public.has_workspace_permission(id, 'workspaces:update'));
CREATE POLICY "Owners delete workspaces"
    ON public.workspaces FOR DELETE TO authenticated
    USING (public.has_workspace_permission(id, 'workspaces:delete'));

CREATE POLICY "Users view system and workspace roles"
    ON public.roles FOR SELECT TO authenticated
    USING (workspace_id IS NULL OR workspace_id IN (SELECT public.get_user_workspace_ids()));
CREATE POLICY "Admins manage custom workspace roles"
    ON public.roles FOR ALL TO authenticated
    USING (workspace_id IS NOT NULL AND public.has_workspace_permission(workspace_id, 'roles:manage'))
    WITH CHECK (workspace_id IS NOT NULL AND public.has_workspace_permission(workspace_id, 'roles:manage'));

CREATE POLICY "Permissions readable by authenticated users"
    ON public.permissions FOR SELECT TO authenticated USING (true);
CREATE POLICY "Role permissions readable by authenticated users"
    ON public.role_permissions FOR SELECT TO authenticated USING (true);
CREATE POLICY "Admins manage custom role permissions"
    ON public.role_permissions FOR ALL TO authenticated
    USING (EXISTS (SELECT 1 FROM public.roles r WHERE r.id = role_permissions.role_id AND r.workspace_id IS NOT NULL AND public.has_workspace_permission(r.workspace_id, 'roles:manage')))
    WITH CHECK (EXISTS (SELECT 1 FROM public.roles r WHERE r.id = role_permissions.role_id AND r.workspace_id IS NOT NULL AND public.has_workspace_permission(r.workspace_id, 'roles:manage')));

CREATE POLICY "Members view peers in same workspace"
    ON public.workspace_members FOR SELECT TO authenticated
    USING (workspace_id IN (SELECT public.get_user_workspace_ids()));
CREATE POLICY "Admins update member status"
    ON public.workspace_members FOR UPDATE TO authenticated
    USING (public.has_workspace_permission(workspace_id, 'members:update'))
    WITH CHECK (public.has_workspace_permission(workspace_id, 'members:update'));
CREATE POLICY "Admins or self remove membership"
    ON public.workspace_members FOR DELETE TO authenticated
    USING (public.has_workspace_permission(workspace_id, 'members:delete') OR user_id = (SELECT auth.uid()));

CREATE POLICY "Members view member roles"
    ON public.member_roles FOR SELECT TO authenticated
    USING (workspace_id IN (SELECT public.get_user_workspace_ids()));
CREATE POLICY "Admins manage member roles"
    ON public.member_roles FOR ALL TO authenticated
    USING (public.has_workspace_permission(workspace_id, 'members:manage'))
    WITH CHECK (public.has_workspace_permission(workspace_id, 'members:manage'));

CREATE POLICY "Authorized members manage invitations"
    ON public.workspace_invitations FOR ALL TO authenticated
    USING (public.has_workspace_permission(workspace_id, 'members:invite'))
    WITH CHECK (public.has_workspace_permission(workspace_id, 'members:invite'));

CREATE POLICY "Authorized members view audit logs"
    ON public.audit_logs FOR SELECT TO authenticated
    USING (public.has_workspace_permission(workspace_id, 'audit:read'));

CREATE POLICY "System plugins readable by authenticated"
    ON public.system_plugins FOR SELECT TO authenticated USING (true);
CREATE POLICY "Platform admins manage system plugins"
    ON public.system_plugins FOR ALL TO authenticated
    USING (COALESCE(auth.jwt() ->> 'role', '') = 'service_role' OR public.is_platform_admin())
    WITH CHECK (COALESCE(auth.jwt() ->> 'role', '') = 'service_role' OR public.is_platform_admin());

CREATE POLICY "Users view own entitlements"
    ON public.user_entitlements FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);
CREATE POLICY "Service role manages entitlements"
    ON public.user_entitlements FOR ALL TO service_role USING (true) WITH CHECK (true);

-- ----------------------------------------------------------------------------
-- 7. Seed Base Permissions, System Roles & Register Identity Plugin
-- ----------------------------------------------------------------------------
INSERT INTO public.permissions (id, module, description) VALUES
    ('workspaces:read',   'identity', 'View workspace profile and metadata'),
    ('workspaces:update', 'identity', 'Update workspace settings and metadata'),
    ('workspaces:delete', 'identity', 'Delete workspace permanently'),
    ('members:read',      'identity', 'View workspace members'),
    ('members:invite',    'identity', 'Invite new workspace members'),
    ('members:update',    'identity', 'Update member status'),
    ('members:manage',    'identity', 'Assign or revoke member roles'),
    ('members:delete',    'identity', 'Remove members from workspace'),
    ('roles:read',        'identity', 'View roles and permissions'),
    ('roles:manage',      'identity', 'Create, update, and delete custom roles'),
    ('audit:read',        'identity', 'View workspace audit logs'),
    ('plugins:read',      'identity', 'View installed system plugins'),
    ('plugins:manage',    'identity', 'Manage system plugins')
ON CONFLICT (id) DO UPDATE SET description = EXCLUDED.description, module = EXCLUDED.module;

INSERT INTO public.roles (id, workspace_id, name, display_name, description, is_system) VALUES
    ('00000000-0000-0000-0000-000000000001', NULL, 'owner',  'Owner',  'Full workspace control and ownership', true),
    ('00000000-0000-0000-0000-000000000002', NULL, 'admin',  'Admin',  'Manage members, resources, and workspace settings', true),
    ('00000000-0000-0000-0000-000000000003', NULL, 'member', 'Member', 'Standard workspace member', true),
    ('00000000-0000-0000-0000-000000000004', NULL, 'viewer', 'Viewer', 'Read-only workspace member', true)
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.role_permissions (role_id, permission_id)
SELECT '00000000-0000-0000-0000-000000000001'::uuid, p.id FROM public.permissions p
ON CONFLICT DO NOTHING;

INSERT INTO public.role_permissions (role_id, permission_id)
SELECT '00000000-0000-0000-0000-000000000002'::uuid, p.id FROM public.permissions p
WHERE p.id <> 'workspaces:delete'
ON CONFLICT DO NOTHING;

INSERT INTO public.role_permissions (role_id, permission_id) VALUES
    ('00000000-0000-0000-0000-000000000003', 'workspaces:read'),
    ('00000000-0000-0000-0000-000000000003', 'members:read'),
    ('00000000-0000-0000-0000-000000000003', 'roles:read'),
    ('00000000-0000-0000-0000-000000000003', 'plugins:read'),
    ('00000000-0000-0000-0000-000000000004', 'workspaces:read'),
    ('00000000-0000-0000-0000-000000000004', 'members:read'),
    ('00000000-0000-0000-0000-000000000004', 'roles:read')
ON CONFLICT DO NOTHING;

SELECT public.register_plugin(
    'identity',
    'Identity & Workspaces',
    '1.0.0',
    'public',
    ARRAY[]::TEXT[],
    'Core Identity, Multi-Workspace Isolation, and RBAC Platform',
    TRUE,
    '{"type": "kernel", "immutable": true}'::jsonb
);
