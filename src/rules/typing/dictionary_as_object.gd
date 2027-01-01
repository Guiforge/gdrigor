class_name Market

var table: Dictionary[String, int] = {"a": 1, "b": 2}
var price: Dictionary
const TABLE := {"a": 1, "b": {"c": 2, "d": 3}}


func _init(p: Dictionary) -> void:
	pass


func place(p: Dictionary) -> void:
	pass


func offer(p) -> void:
	print(p["from"], p["what"])


func literals(v) -> void:
	v.offer({"from": 1, "what": "peace"}) # reported
	v.place({"from": 1, "what": "peace"})
	var a: Dictionary = {x = 1, y = 2} # reported
	var b: Dictionary[String, Variant] = {"x": 1, "y": 2} # reported
	table = {"a": 1, "b": 2}


# A list or a table of similar objects is one mistake.
var list := [
	{"a": 1, "b": 2}, # reported
	{"a": 3, "b": 4},
]
var table_of_objects := {
	"u": {"a": 1, "b": 2}, # reported
	"v": {"a": 3, "b": 4},
}


# `dictionary-return` reports it.
func returned() -> Dictionary:
	return {"a": 1, "b": 2}


# A class always has its fields: it cannot leave out `note`.
func with_optional_keys(c) -> Dictionary:
	var d := {"a": 1, "b": "x"}
	if c:
		d.note = c
	return d


func with_all_its_keys(c) -> Dictionary:
	var d := {"a": 1, "b": "x"} # reported
	d.note = c
	if c:
		d.a = 2
	return d


# A single key, keys that cannot be fields, a computed key.
func not_objects() -> void:
	place({"a": 1})
	place({"2": 1, "a b": 2})
	place({"2": 1, "3": 2})
	place({"a b": 1, "c d": 2})
	place({R.X: 1, "a": 2, "b": 3})


# The field, function or constructor of another class says nothing about this one, and neither does
# a project function named `assign`.
class Inner:
	var price: Dictionary[String, int]


	func _init(p: Dictionary[String, int]) -> void:
		pass


	func place(p: Dictionary[String, int]) -> void:
		pass


	func assign(p) -> void:
		pass


	func compare(o) -> void:
		price.assign({"a": 1, "b": 2}) # reported
		place({"a": 1, "b": 2})
		o.place({"a": 1, "b": 2}) # reported
		o.price = {"a": 1, "b": 2} # reported
		Inner.new({"a": 1, "b": 2})
		Market.new({"a": 1, "b": 2}) # reported


# The list becomes JSON.
func publish(file: FileAccess) -> void:
	var saved := []
	var kept := []
	saved.append({"a": 1, "b": 2})
	kept.append({"a": 1, "b": 2}) # reported
	kept.append({"a": 1, "b": 2}.size()) # reported
	file.store_line(JSON.stringify({"version": 1, "saved": saved, "count": kept.size()}))
