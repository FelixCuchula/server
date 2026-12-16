INSERT INTO
    users (email, password_hash)
VALUES
    ('admin@correo.com', '__PASSWORD_HASH__'),
    ('ventas@correo.com', '__PASSWORD_HASH__'),
    ('cliente@correo.com', '__PASSWORD_HASH__') ON CONFLICT (email) DO NOTHING;