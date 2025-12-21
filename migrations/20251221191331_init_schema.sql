-- Add migration script here
-- extensiones necesarias
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";

-- conexiones activas
CREATE TABLE connections (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    connected_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- paquetes binarios (buffer raw)
CREATE TABLE packets (
    id BIGSERIAL PRIMARY KEY,
    connection_id UUID NOT NULL REFERENCES connections(id),
    payload BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
