func untyped(r) -> void: # reported
	print(r["a"], r.get("b", 0))


func dictionary(r: Dictionary) -> void: # reported
	print(r.a, r["b"])


func read_and_written(r: Dictionary) -> void: # reported
	r["a"] += 1
	print(r["b"])


func single_key(r) -> void:
	print(r["a"], r["a"], r[i])


# Other code needs a dictionary.
func passed_on(r: Dictionary) -> void:
	print(r.a, r.b)
	save(r)


func copied(r: Dictionary) -> void:
	var copy := r.duplicate()
	print(r.a, r.b, copy)


func partly_passed_on(r: Dictionary) -> void: # reported
	save(r.a, r.b)
	print(r)


func typed_table(r: Dictionary[String, int]) -> void:
	print(r["a"], r["b"])


func typed_object(n: Node) -> void:
	print(n.get("a"), n.get("b"))


func fields(v) -> void:
	print(v.x, v.y)


func only_written(r: Dictionary) -> void:
	r["a"] = 1
	r["b"] = 2
	r.c = 1
	r.d = 1
	r.clear()
	r.merge({})


# The list decides the type of `a` and `b`.
func sort(list) -> Callable:
	list.sort_custom(func(a: Dictionary, b: Dictionary): return a.x < b.x if a.y == b.y else a.y < b.y)
	list.filter(func(a: Dictionary) -> bool: return a.x < a.y) # reported
	return func(a: Dictionary, b: Dictionary) -> bool: return a.x < b.x if a.y == b.y else a.y < b.y


func _validate_property(p: Dictionary) -> void:
	print(p.name, p.usage)
