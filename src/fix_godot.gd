# Run by the test `godot_prints_the_same` of `fix.rs`: every fix of `--fix`, in the places where
# rewriting could change what Godot prints. Every line must print something that depends on it.
extends SceneTree

const LIMIT := 3

var _items: Array[int] = [1, 2]
var untyped_list = [1]
var untyped_dict = {1: "a", &"name": 2, "other": 3, 2.0: 4}
var typed_dict: Dictionary[String, int] = {"a": 1}
var box := Box.new()
var total := 0
var ratio: float = 10.0
var word = "n=%d"
var position := Vector2(1, 2)
var _watched: int = 0
var watched: int:
	get:
		print("get watched")
		return _watched
	set(value):
		print("set watched ", value)
		_watched = value


class Box:
	var content := [0]
	var count: int = 5:
		set(value):
			print("set count ", value)
			count = value
	var map := {"k": 1}


func _init() -> void:
	sizes([], {}, PackedInt32Array(), "")
	sizes([1, 2], {1: 1}, PackedInt32Array([1]), "x")
	lookups(1)
	lookups("name")
	lookups(&"other")
	lookups(2)
	lookups(1.0)
	lookups(null)
	bools(1, 1)
	bools(1, 2)
	ranges(0)
	ranges(4)
	ranges(-2)
	augmented()
	ignores([])
	negations(1, [1], [false])
	negations(2, [1], [true])
	negations(box, [], [])
	quit()


func sizes(l: Array, d: Dictionary, packed: PackedInt32Array, x) -> void:
	print(l.size() == 0, l.size() > 0, l.size() != 0, l.size() <= 0, l.size() < 1, l.size() >= 1)
	print(0 == l.size(), 0 < l.size(), 0 != d.size(), 1 > d.size(), 1 <= packed.size())
	print(not l.size() == 0, not l.size() > 0, !l.size() == 0, not (l.size() > 0))
	print(not not l.size() > 0, l.size() > 0 == false, false == (l.size() > 0))
	print(l.size() > 0 and d.size() == 0, l.size() == 0 or d.size() > 0)
	print(l.size() > 0 if d.size() == 0 else packed.size() != 0)
	print([l.size() > 0, d.size() == 0], {l.size() == 0: d.size() > 0})
	print((l).size() == (0), untyped_list.size() == 0, box.content.size() > 0)
	print(d.keys().size() == 0, str(x).split("x").size() > 0)
	var a := l.size() == 0
	var b := not d.size() > 0
	var c = packed.size() > 0
	var e: bool = untyped_list.size() < 1
	print(a, b, c, e)
	print(
		l.size() == 0
		and d.size() == 0
	)
	var count := func() -> bool: return l.size() > 0
	print(count.call(), "%s" % (l.size() > 0), str(l.size() > 0) + "!")
	if l.size() > 0:
		print("has")
	elif d.size() == 0:
		print("empty")
	while l.size() > 0 and total < 2:
		total += 1
	print(total)
	match d.size() > 0:
		true:
			print("d")
		_:
			print("no d")


func lookups(k) -> void:
	print(k in untyped_dict.keys(), k not in untyped_dict.keys(), not k in untyped_dict.keys())
	print(k in (untyped_dict.keys()), (k in box.map.keys()) == false)
	if k is String or k is StringName:
		print(k in typed_dict.keys(), String(k) + "x" in typed_dict.keys())
	var a := "other" in untyped_dict.keys()
	var b = k in {k: 1}.keys()
	print(a, b, k in untyped_dict.keys() and k in box.map.keys())
	print(1 if k in untyped_dict.keys() else 0, [k in untyped_dict.keys()])
	var chosen = k if k in untyped_dict.keys() else "none"
	print(chosen)


func bools(a: int, b: int) -> void:
	print(true if a == b else false, false if a == b else true)
	print(true if a < b and a > 0 else false, false if a < b or b > 0 else true)
	print(false if not a == b else true, false if (a in [b]) else true)
	print(true if untyped_dict is Dictionary else false, false if a != b else true)
	print((false if a == b else true) == false, not (true if a == b else false))
	print(1 if (true if a == b else false) else 2)
	var x = true if a > b else false
	var y: bool = false if a >= b else true
	var z := true if a <= b else false
	print(x, y, z)
	print(same(a, b), differs(a, b), untyped(a, b), nested(a, b))
	var check := func() -> bool: return false if a == b else true
	print(check.call())


func same(a, b) -> bool:
	if a == b:
		return true
	else:
		return false


func differs(a, b) -> bool:
	if a == b or a > 100:
		return false
	else:
		return true


func untyped(a, b):
	if not a < b:
		return false
	else:
		return true


func nested(a, b) -> bool:
	for i in range(0, 1):
		if a + i != b:
			return true
		else:
			return false
	return false


func ranges(n: int) -> void:
	for i in range(0, n):
		print(i)
	for i: int in range(0, LIMIT - 1):
		print(i)
	print(range(0, n), range(0, n + 1), range(0, 2.5), range(0, -n))
	print(
		range(
			0,
			n
		)
	)


func augmented() -> void:
	total = total + 1
	total = total - 3
	total = total * 7
	total = total / 2
	total = total % 3
	print(total)
	total = total + 2.7
	print(total)
	total = total / 0.3
	print(total)
	ratio = ratio / 4
	ratio = ratio * 3
	print(ratio)
	word = word % 7
	print(word)
	position = position * 2
	position.x = position.x + 1.5
	position = position / 4.0
	print(position)
	var list := [10, 20]
	list[1] = list[1] % 7
	list[total % 2] = list[total % 2] - 1
	print(list)
	var tint := Color(0.5, 0.5, 0.5)
	tint = tint * 0.5
	tint.a = tint.a - 0.25
	print(tint)
	box.count = box.count + 1
	box.map.k = box.map.k * 10
	box.map["k"] = box.map["k"] + 1
	box.content[0] = box.content[0] + 1
	print(box.count, box.map, box.content)
	self.total = self.total + 1
	watched = watched + 2
	self.watched = self.watched * 5
	var i := 0
	while i < 3:
		i = i + 1
	print(i, total, _watched)


func negations(x, l: Array, flags: Array) -> void:
	print(not x in l, !x in l, not (x in l), not(x in l), not x in flags)
	print(not x in l and flags.size() > 0, not x in l or flags.size() > 0)
	print(not not x in l, not !x in l, (not x) in flags, not x in (flags if l else l))
	print(x == null or not x in l, not x in l if flags else x is Box, [not x in l, !x in flags])
	print(not x is Box, !x is Box, not (x is Box), not x is Array or l.size() == 0)
	print(not not x is Box, false == not x is Box, not x is Box == false)
	print(
		not x in l
		and not
		x is Box
	)
	if not x in l:
		print("absent")
	elif not x is Box:
		print("not a box")
	var count := func() -> bool: return not x in l
	print(count.call(), "%s" % [not x is Box], str(not x in l) + "!")


func ignores(l: Array) -> void:
	# gdrigor: ignore=size-zero (nothing left to silence)
	print(l)
	print(l.size() == 0) # gdrigor: ignore=size-zero,in-keys (one of them is useless)
	var text := "# gdrigor: ignore=in-keys (in a string)"
	print(text)
	# gdrigor: ignore=in-keys (useless)
	var s = """
	l.size() == 0
	"""
	print(s, l.size() \
			== 0)
