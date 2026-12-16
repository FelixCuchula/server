INSERT INTO
    roles (name)
VALUES
    ('admin'),
    ('ventas'),
    ('cliente') ON CONFLICT (name) DO NOTHING;

INSERT INTO
    user_roles (user_id, role_id)
SELECT
    u.id,
    r.id
FROM
    users u
    JOIN roles r ON u.email = r.name || '@correo.com' ON CONFLICT DO NOTHING;