func untyped(r) -> void: # reported
	print(r["a"], r.get("b", 0))


func dictionary(r: Dictionary) -> void: # reported
	print(r.a, r["b"])


func read_and_written(r: Dictionary) -> void: # reported
	r["a"] += 1
	print(r["b"])


func single_key(r) -> void:
	print(r["a"], r["a"], r[i])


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


func _validate_property(p: Dictionary) -> void:
	print(p.name, p.usage)
