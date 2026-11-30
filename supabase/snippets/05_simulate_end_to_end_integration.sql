-- E2E verification across Workspaces, Devices, Browsers, Workflows, Jobs & Execution Logs
DO $$
DECLARE
    v_user_id     UUID;
    v_workspace_id UUID;
    v_device_id   UUID;
    v_profile_id  UUID;
    v_workflow_id UUID;
    v_job_id      UUID;
BEGIN
    SELECT u.id, wm.workspace_id INTO v_user_id, v_workspace_id
    FROM auth.users u
    JOIN public.workspace_members wm ON wm.user_id = u.id
    WHERE u.email = 'admin@operon.tuquet.com'
    LIMIT 1;

    IF v_user_id IS NULL THEN
        RAISE NOTICE 'Seed user admin@operon.tuquet.com not found — skipping simulation.';
        RETURN;
    END IF;

    INSERT INTO operon.devices (workspace_id, name, machine_fingerprint, device_token_hash, status)
    VALUES (v_workspace_id, 'e2e-verify-node', 'e2e-fp-' || gen_random_uuid(), encode(extensions.digest('test-token', 'sha256'), 'hex'), 'online')
    RETURNING id INTO v_device_id;

    INSERT INTO operon.browser_profiles (workspace_id, name, status, created_by)
    VALUES (v_workspace_id, 'E2E Verification Profile', 'idle', v_user_id)
    RETURNING id INTO v_profile_id;

    INSERT INTO operon.workflows (workspace_id, name, description, graph_data)
    VALUES (v_workspace_id, 'E2E Verification Flow', 'Automated E2E verification graph', '{"nodes":[],"edges":[]}'::jsonb)
    RETURNING id INTO v_workflow_id;

    INSERT INTO operon.jobs (workspace_id, workflow_id, profile_id, device_id, status)
    VALUES (v_workspace_id, v_workflow_id, v_profile_id, v_device_id, 'pending')
    RETURNING id INTO v_job_id;

    INSERT INTO operon.execution_logs (job_id, level, message, metadata)
    VALUES (v_job_id, 'info', 'E2E simulation job queued', jsonb_build_object('snippet', '05_simulate_end_to_end_integration.sql'));
END $$;
