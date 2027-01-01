func untyped():
	return {"a": 1, "b": x} # reported


func bare_dictionary() -> Dictionary:
	return ({a = 1, b = 2}) # reported


func single_key():
	return {"a": 1}


func typed_table() -> Dictionary[String, int]:
	return {"a": 1, "b": 2}


func _get_state() -> Dictionary:
	return {"a": 1, "b": 2}


func computed_keys():
	return {R.GOLD: 1, R.WOOD: 2}
