func untyped():
	return [a, 2] # reported


func bare_array() -> Array:
	return [a, b, 3, 4] # reported


func typed_list() -> Array[Vector2i]:
	return [a, b]


func packed() -> PackedInt32Array:
	return [1, 2]


func one_value():
	return [a]


func long_list():
	return [1, 2, 3, 4, 5]


func _structured_text_parser(a, t):
	return [a, t]


# The engine declares `-> PackedStringArray`: no other type compiles.
func _get_configuration_warnings():
	return ["a", "b"]
