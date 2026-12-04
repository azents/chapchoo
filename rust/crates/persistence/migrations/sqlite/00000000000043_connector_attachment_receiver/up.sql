ALTER TABLE connector_connections ADD COLUMN attachment_receiver BOOLEAN NOT NULL DEFAULT FALSE
    CHECK(attachment_receiver IN (0,1));
