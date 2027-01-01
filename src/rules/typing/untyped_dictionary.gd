var members: Dictionary # reported
var typed: Dictionary[String, int] = {}


func types() -> void:
	var literal := {} # reported
	var anything: Dictionary[Variant, Variant] = {} # reported
	var any_key: Dictionary[Variant, int] = {} # reported


# A more precise rule reports these: an object, a parameter read by its keys, a returned object.
var object: Dictionary = {"x": 1, "y": 2}


func local_object() -> void:
	var c := {"x": 1, "y": 2}


func read(p: Dictionary) -> void:
	print(p["a"], p["b"])


func returned() -> Dictionary:
	return {"x": 1, "y": 2}


# The engine imposes these.
func from_engine(o) -> void:
	for p: Dictionary in o.get_property_list():
		pass


func _validate_property(p: Dictionary) -> void:
	pass


# The caller of a lambda chooses the type: `Dictionary[String, int]` does not accept a `Dictionary`.
func sorted_by_name(list) -> void:
	list.sort_custom(func(a: Dictionary, b: Dictionary): return a.name < b.name)
	var compare := func(a: Dictionary): return a.name # reported


# Parsed JSON has no content type.
func parsed(text: String, json: JSON, o) -> void:
	var direct: Dictionary = JSON.parse_string(text)
	var from_data := json.get_data() as Dictionary
	var data: Variant = JSON.parse_string(text)
	if not data is Dictionary:
		return
	var tested: Dictionary = data
	if json.data is Dictionary:
		var tested_data: Dictionary = json.data
	var data_of_json: Dictionary = json.data
	var untested: Dictionary = o.stock # reported


# What becomes JSON has values of several types.
func exported(file: FileAccess) -> void:
	var data := {}
	data["hp"] = 1
	file.store_line(JSON.stringify(data))
	var kept := {} # reported
