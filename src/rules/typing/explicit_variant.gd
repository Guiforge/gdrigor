var member: Variant # reported
var tested_elsewhere: Variant
var nothing_yet: Variant = null
signal hit(v: Variant)
signal got(id: int, message: Variant)


func passed_on(b: Variant) -> Variant:
	return b


# Testing another name, or comparing with something else than `null`, says nothing.
func not_tested(list, e, typed: Array[int], table: Dictionary[int, City]) -> void:
	var a: Variant = list[0] # reported
	if a == 1 or e is int or is_instance_valid(e):
		pass
	for b: Variant in typed: # reported
		print(b)
	for c: Variant in [1, 2]: # reported
		print(c)
	for d: Variant in table.keys(): # reported
		print(d)


# The source says nothing of its elements.
func untyped_sources(list, table: Dictionary, any: Array[Variant]) -> void:
	for a: Variant in list:
		print(a)
	for b: Variant in table:
		print(b)
	for c: Variant in any:
		print(c)
	for d: Variant in table.values():
		print(d)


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
	var awaited: Variant = await returns_variant()
	var h: Variant = returns_int() # reported
	var copy: Variant = o.duplicate() # reported
	var city: Variant = City.new() # reported


# The other value can be anything.
func compared(o, list, v: Variant) -> void:
	var a: Variant = list[0]
	var b: Variant = list[1]
	var c: Variant = o.tested_elsewhere
	var d: Variant = o.size # reported
	if a == v or o.tested_elsewhere != b:
		print(c, d)


func returns_variant() -> Variant:
	return null


func returns_int() -> int:
	return 1


# Only the callers know what a parameter receives.
func show(v: Variant) -> void:
	print(v)


# Every `return` gives the same type.
func same_type(c) -> Variant: # reported
	if c:
		return 1
	return returns_int() if c > 1 else 3


func two_types(c) -> Variant:
	if c:
		return 1
	return "a"


func unknown_type(c) -> Variant:
	if c:
		return 1
	return c


func sometimes_nothing(c) -> Variant:
	if c:
		return
	return 1


func returns_what_varies() -> Variant:
	return returns_variant()


func has_no_return() -> Variant:
	assert(false)
