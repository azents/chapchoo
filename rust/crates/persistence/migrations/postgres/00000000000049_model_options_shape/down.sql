UPDATE conversation_model_scopes
SET advertised_options = (advertised_options::jsonb -> 'models')::text
WHERE advertised_options::jsonb -> 'permission_modes' = '[]'::jsonb;
