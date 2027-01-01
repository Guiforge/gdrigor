var member: Variant # reported
var tested_elsewhere: Variant
var nothing_yet: Variant = null
signal hit(v: Variant) # reported
signal got(id: int, message: Variant)


func passed_on(b: Variant) -> Variant: # reported # reported
	return b


# Testing another name, or comparing with something else than `null`, says nothing.
func not_tested(list, e) -> void:
	var a: Variant = list[0] # reported
	if a == 1 or e is int or is_instance_valid(e):
		pass
	for b: Variant in list: # reported
		print(b)


func is_type_tested(v: Variant) -> Variant:
	if v is Array:
		pass
	return v


func is_type_matched(v: Variant) -> void:
	match typeof(v):
		_:
			pass


# A node that may be freed, a value or nothing, a type test.
func varies(n: Variant, list) -> void:
	if is_instance_valid(n) or tested_elsewhere is int:
		pass
	var a: Variant = list[0]
	if a != null:
		pass
	for b: Variant in list:
		if null == (b):
			pass
	for c: Variant in list:
		if not is_instance_valid(c):
			pass
	var d: Variant = list[1]
	if d is int:
		pass


func nullable(b: Variant = null) -> Variant:
	if b:
		return null
	return 1


# The engine imposes the signature.
func _set(p: StringName, v: Variant) -> bool:
	return false


func _get(p: StringName) -> Variant:
	return null


func results(d, c, o) -> void:
	var a: Variant = d.get(1)
	var with_default: Variant = d.get(1, 0) # reported
	var b: Variant = c.call()
	var e: Variant = o.segment_intersects_segment(1)
	var f: Variant = JSON.parse_string(d)
	var g: Variant = returns_variant()
	var h: Variant = returns_int() # reported
	var copy: Variant = o.duplicate() # reported
	var city: Variant = City.new() # reported


func returns_variant() -> Variant:
	return null


func returns_int() -> int:
	return 1


# The engine chooses the value.
func _ready() -> void:
	meta_clicked.connect(on_meta)
	label.connect("meta_clicked", on_label_meta.bind(1))
	label.meta_clicked.connect(func(m: Variant): print(m))
	DisplayServer.accessibility_update_add_action(e, a, on_action.bind(1))
	got.emit(1, bytes_to_var(p))
	# The project chooses it.
	hit.connect(on_hit)
	hit.emit(3)
	list.map(each)
	City.all.map(each)
	City.visit(each)


func on_meta(m: Variant) -> void:
	pass


func on_label_meta(m: Variant, i: int) -> void:
	pass


func on_action(d: Variant, i: int) -> void:
	pass


func on_hit(v: Variant) -> void: # reported
	pass


func each(v: Variant) -> void: # reported
	pass


func visit(f: Callable) -> void:
	pass


# The engine takes any value, but not any name.
func save_setting(key: String, value: Variant) -> void:
	config.set_value("s", key, value)


func save_data(value: Variant) -> void:
	file.store_var(value)


func save_name(v: Variant) -> void: # reported
	set_meta(v, 1)


func show(v: Variant) -> void: # reported
	print(v)


func same_name(other: Variant) -> void: # reported
	pass


func save_other(other: int) -> void:
	set_meta(&"a", other)
