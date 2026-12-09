UPDATE conversation_model_scopes
SET advertised_options = json_extract(advertised_options, '$.models')
WHERE json_array_length(advertised_options, '$.permission_modes') = 0;
