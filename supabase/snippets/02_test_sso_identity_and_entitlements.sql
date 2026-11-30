-- Identity -> Workspaces -> Operon relational integrity verification
SELECT
    u.id AS user_id,
    u.email,
    p.full_name,
    w.id AS workspace_id,
    w.name AS workspace_name,
    COUNT(DISTINCT obp.id) AS total_browser_profiles,
    COUNT(DISTINCT od.id) AS total_devices
FROM auth.users u
LEFT JOIN public.profiles p ON p.id = u.id
LEFT JOIN public.workspace_members wm ON wm.user_id = u.id
LEFT JOIN public.workspaces w ON w.id = wm.workspace_id
LEFT JOIN operon.browser_profiles obp ON obp.workspace_id = w.id
LEFT JOIN operon.devices od ON od.workspace_id = w.id
GROUP BY u.id, u.email, p.full_name, w.id, w.name;
