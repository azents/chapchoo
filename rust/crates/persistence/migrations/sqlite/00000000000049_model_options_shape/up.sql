UPDATE conversation_model_scopes
SET advertised_options = json_object(
    'models', json(advertised_options),
    'permission_modes', json('[]')
)
WHERE json_type(advertised_options) = 'array';
