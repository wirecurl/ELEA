UPDATE assets SET width = p.width, height = p.height, duration_ms = p.duration_ms, seq = (SELECT value + 1 FROM sequence)
FROM resources p
WHERE p.id = assets.primary_resource_id
    AND (assets.width, assets.height, assets.duration_ms) IS NOT (p.width, p.height, p.duration_ms);
DELETE FROM duplicate_checks WHERE asset_id IN (SELECT id FROM assets WHERE seq > (SELECT value FROM sequence));
UPDATE sequence SET value = value + 1 WHERE EXISTS (SELECT 1 FROM assets WHERE seq > value);
