-- Schema inventory & isolation verification across public, operon, secrets
SELECT
    table_schema,
    COUNT(table_name) AS total_tables,
    CASE
        WHEN table_schema = 'public'  THEN 'Identity, Workspaces, RBAC & Public RPC Perimeter'
        WHEN table_schema = 'operon'  THEN 'Browser Profiles, Devices, Workflows & Jobs'
        WHEN table_schema = 'secrets' THEN 'Zero-Knowledge Vault'
        ELSE 'Supabase Internal Schema'
    END AS description
FROM information_schema.tables
WHERE table_schema NOT IN ('pg_catalog', 'information_schema')
GROUP BY table_schema
ORDER BY total_tables DESC;
