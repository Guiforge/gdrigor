var members: Array # reported
var typed: Array[int] = [1]
const RANKS := [1, 2] # reported


func types(list: Array) -> Array: # reported # reported
	var literal := [] # reported
	for item: Array in list: # reported
		pass
	var cast: Array[Variant] = literal as Array # reported # reported
	return list


# Godot refuses `...rest: Array[int]`.
func rest(...list: Array) -> void:
	pass


func type_test(v) -> void:
	if v is Array:
		pass


# The engine imposes the signature.
func _get_property_list() -> Array:
	return []


func _iter_init(iter: Array) -> bool:
	return true


# `tuple-return` reports these.
func tuple() -> Array:
	return [1, 2]


func lambda(list) -> void:
	list.map(func(p) -> Array: return [p, 1])


# `add_surface_from_arrays` wants a bare `Array`: each position has its own type.
var mesh_arrays := []


func build(mesh) -> void:
	self.mesh_arrays.resize(ArrayMesh.ARRAY_MAX)
	var a := []
	a.resize(Mesh.ARRAY_MAX)
	var b: Array = []
	b.resize(Mesh.ARRAY_MAX)
	var c: Array = mesh.surface_get_arrays(0)


func another_size() -> void:
	var a := [] # reported
	a.resize(3)
	var b := [] # reported


func another_function(b) -> void:
	b.resize(Mesh.ARRAY_MAX)


func exported(file: FileAccess) -> void:
	var saved := []
	saved.append(1)
	file.store_line(JSON.stringify({"saved": saved}))


func sorted_by_first(lists) -> void:
	lists.sort_custom(func(a: Array, b: Array): return a[0] < b[0])
