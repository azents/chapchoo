UPDATE conversation_model_scopes
SET advertised_options = jsonb_build_object(
    'models', advertised_options::jsonb,
    'permission_modes', '[]'::jsonb
)::text
WHERE jsonb_typeof(advertised_options::jsonb) = 'array';
