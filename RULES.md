# Rules

Every alert carries the name of a rule. Look that name up on this page.

Each rule has a bad example, which is reported, and a good one, which is not.

Settings live in `gdrigor.toml`, next to `project.godot`. Three of them matter for every rule:

- `disable = ["size-zero"]` turns rules off.
- `tests` lists the files that are tests, `["test_*", "*_test.gd", "test/*", "tests/*"]` by default. A pattern is compared to the file name, or to the whole path from the project folder if it contains a `/`. Rules marked *Not in tests.* skip these files.
- `exclude` lists the folders that are read but never judged, `["addons"]` by default.

*Fixed by `--fix`.* marks a rule whose alerts `gdrigor --fix` can correct. It leaves to you those where the code might behave differently, or lose a comment.

*Off by default.* marks a rule that runs only when it is listed in `enable`. *Needs `key`.* marks a rule that stays silent until that key is set.

`read-error` is not a rule: the file could not be read or parsed. It cannot be disabled or ignored.

## Summary

**Naming**

| Rule | Reports |
| --- | --- |
| [function-name](#function-name) | a function that is not in `snake_case` |
| [class-name](#class-name) | a `class_name` that is not in `PascalCase` |
| [signal-name](#signal-name) | a signal that is not in `snake_case` |
| [variable-name](#variable-name) | a variable that is not in `snake_case` |
| [function-argument-name](#function-argument-name) | an argument that is not in `snake_case` |
| [loop-variable-name](#loop-variable-name) | a `for` variable that is not in `snake_case` |
| [enum-name](#enum-name) | an enum that is not in `PascalCase` |
| [enum-member-name](#enum-member-name) | an enum member that is not in `CONSTANT_CASE` |
| [constant-name](#constant-name) | a constant that is not in `CONSTANT_CASE` |

**Structure**

| Rule | Reports |
| --- | --- |
| [comparison-with-itself](#comparison-with-itself) | `x == x` |
| [duplicated-load](#duplicated-load) | the same file loaded twice |
| [no-else-return](#no-else-return) | an `else` after a `return` |
| [private-access](#private-access) | a `_name` member used from another class |
| [standalone-expression](#standalone-expression) | a line that does nothing |
| [unnecessary-pass](#unnecessary-pass) | a `pass` next to other code |
| [unused-argument](#unused-argument) | a parameter that is never read |

**Common mistakes**

| Rule | Reports |
| --- | --- |
| [size-zero](#size-zero) | `size() == 0` instead of `is_empty()` |
| [self-assignment](#self-assignment) | `x = x` |
| [duplicate-match-pattern](#duplicate-match-pattern) | the same pattern twice in a `match` |
| [duplicate-condition](#duplicate-condition) | the same condition twice in an `if`/`elif` chain |
| [in-keys](#in-keys) | `k in d.keys()` |
| [modified-while-iterating](#modified-while-iterating) | removing from a list while looping over it |
| [ignored-result](#ignored-result) | a computed result that is thrown away |
| [map-for-side-effect](#map-for-side-effect) | `map()` used as a loop |
| [format-arguments](#format-arguments) | a format string with the wrong number of values |
| [loop-variable-overwrite](#loop-variable-overwrite) | a value written to the `for` variable, then lost |
| [non-strict-sort-comparator](#non-strict-sort-comparator) | a sort that uses `<=`, `>=` or random numbers |
| [nan-comparison](#nan-comparison) | `x == NAN` |
| [collapsible-else-if](#collapsible-else-if) | an `else` that only holds an `if` |
| [needless-bool](#needless-bool) | `true if c else false` |
| [identical-branches](#identical-branches) | an `if` and an `else` that do the same thing |
| [range-zero-start](#range-zero-start) | `range(0, n)` |
| [repeated-string](#repeated-string) | the same word tested in three files |
| [too-many-arguments](#too-many-arguments) | more than six required parameters |

**Conventions**

| Rule | Reports |
| --- | --- |
| [global-random](#global-random) | a random draw that cannot be replayed |
| [copied-name](#copied-name) | a text typed by hand when a constant holds it |
| [unseeded-rng](#unseeded-rng) | a random number generator without a seed |
| [copied-color](#copied-color) | a color copied from the palette |
| [off-scale-spacing](#off-scale-spacing) | a UI spacing outside the allowed list |
| [button-without-focus-none](#button-without-focus-none) | a button that can take keyboard focus |
| [banned-word](#banned-word) | a word you never want to show to players |
| [hardcoded-user-path](#hardcoded-user-path) | a `user://` path written by hand |
| [small-font](#small-font) | a font size below your minimum |
| [unconditional-redraw](#unconditional-redraw) | a redraw on every frame, beside calls made on change |
| [missing-res-path](#missing-res-path) | a `res://` file that does not exist |
| [missing-uid](#missing-uid) | a script without its `.uid` file |
| [undocumented-script](#undocumented-script) | a script without a `##` comment at the top |

**Godot**

| Rule | Reports |
| --- | --- |
| [objects-from-file](#objects-from-file) | reading data in a way that can run code |
| [load-user-resource](#load-user-resource) | `load` on a `user://` file |
| [unchecked-file-open](#unchecked-file-open) | a file used without checking that it opened |
| [await-killable-tween](#await-killable-tween) | waiting for a tween that can be killed |
| [tween-without-kill](#tween-without-kill) | a tween restarted without killing the old one |
| [unbound-tree-tween](#unbound-tree-tween) | a tween that outlives its node |
| [await-in-process](#await-in-process) | an `await` in code that runs every frame |
| [load-in-process](#load-in-process) | a load or a search on every frame |
| [typed-array-from-map](#typed-array-from-map) | the result of `map` stored in a typed array |
| [shallow-nested-copy](#shallow-nested-copy) | a copy that still shares its content |
| [assert-with-side-effect](#assert-with-side-effect) | an action hidden in an `assert` |
| [string-signal-connect](#string-signal-connect) | a signal named by a string |
| [fragile-node-path](#fragile-node-path) | a node path that breaks easily |
| [find-child-unowned](#find-child-unowned) | a search that misses nodes created by code |
| [shared-resource-mutation](#shared-resource-mutation) | a change to a shared resource |
| [allocation-in-draw](#allocation-in-draw) | a style, font or texture created on every frame, or in a loop of `_draw` |
| [await-in-live-iteration](#await-in-live-iteration) | an `await` while looping over a shared list |
| [regex-in-loop](#regex-in-loop) | a regular expression compiled again and again |
| [unchecked-regex-match](#unchecked-regex-match) | a `search` result used without a check |
| [invalid-regex](#invalid-regex) | a malformed pattern |
| [misplaced-doc-comment](#misplaced-doc-comment) | a `##` comment that Godot ignores |
| [await-emitted-signal](#await-emitted-signal) | an `await` on a signal that was just emitted |
| [use-after-free](#use-after-free) | an object used after `free()` |
| [repeated-lambda-connect](#repeated-lambda-connect) | a lambda connected again on every call |
| [remove-child-without-free](#remove-child-without-free) | a node removed, then forgotten |
| [call-by-literal-name](#call-by-literal-name) | `call("name")` instead of a checked call |
| [inexact-float-equality](#inexact-float-equality) | `x == 1.1` |
| [missing-signal-method](#missing-signal-method) | a signal connected in a scene to a method that does not exist |
| [missing-node-path](#missing-node-path) | a `$Path` that no scene using the script has |

**Typing**

| Rule | Reports |
| --- | --- |
| [untyped-array](#untyped-array) | an `Array` without an element type |
| [untyped-dictionary](#untyped-dictionary) | a `Dictionary` without types |
| [variant-dictionary-value](#variant-dictionary-value) | `Dictionary[K, Variant]` |
| [untyped-nested-container](#untyped-nested-container) | a list of lists or of dictionaries |
| [explicit-variant](#explicit-variant) | `Variant` written as a type |
| [dictionary-return](#dictionary-return) | `return {...}` with fixed keys |
| [tuple-return](#tuple-return) | `return [a, b]` |
| [parameter-read-by-keys](#parameter-read-by-keys) | a parameter read through several fixed keys |
| [dictionary-as-object](#dictionary-as-object) | a dictionary used as an object |
| [int-constants-as-enum](#int-constants-as-enum) | constants that count 0, 1, 2 |
| [two-bool-parameters](#two-bool-parameters) | two boolean parameters |

**Quality**

| Rule | Reports |
| --- | --- |
| [function-too-long](#function-too-long) | a function of more than 80 lines |
| [too-complex](#too-complex) | too many paths in a function |
| [deep-nesting](#deep-nesting) | more than four nested blocks |
| [file-too-long](#file-too-long) | a script of more than 1000 lines |
| [identical-elif](#identical-elif) | two neighboring branches that do the same thing |
| [commented-out-code](#commented-out-code) | code left in a comment |
| [inner-class-name](#inner-class-name) | an inner class that is not in `PascalCase` |
| [collapsible-if](#collapsible-if) | an `if` that only holds an `if` |
| [negated-comparison](#negated-comparison) | `not (a == b)` |
| [non-augmented-assignment](#non-augmented-assignment) | `a = a + 1` |
| [has-then-index](#has-then-index) | `d[k] if d.has(k) else x` |
| [nested-ternary](#nested-ternary) | a ternary inside a ternary |
| [unknown-doc-param](#unknown-doc-param) | documentation that names a missing parameter |

**Unused code**

| Rule | Reports |
| --- | --- |
| [unused-function](#unused-function) | a function that nothing calls |
| [unused-constant](#unused-constant) | a constant that nothing reads |
| [unused-signal](#unused-signal) | a signal that nothing emits or listens to |
| [unused-member](#unused-member) | a class variable that is never used |
| [unused-class](#unused-class) | a class that nothing uses |
| [unused-enum-member](#unused-enum-member) | an enum value that is never used |
| [only-used-by-tests](#only-used-by-tests) | game code that only tests use |
| [incomplete-enum-match](#incomplete-enum-match) | a `match` that forgets values of an enum |
| [unknown-input-action](#unknown-input-action) | an input action missing from `project.godot` |
| [unused-script](#unused-script) | a script that nothing refers to |

**Tests**

| Rule | Reports |
| --- | --- |
| [test-never-run](#test-never-run) | a test function that nothing running reaches |
| [test-without-check](#test-without-check) | a test step that checks nothing |
| [always-true-check](#always-true-check) | a check that cannot fail |
| [duplicate-check-name](#duplicate-check-name) | two checks with the same name in a file |

**Ignore comments**

| Rule | Reports |
| --- | --- |
| [invalid-ignore](#invalid-ignore) | a malformed ignore comment |
| [unused-ignore](#unused-ignore) | an ignore comment that no longer hides anything |

## Naming

These nine rules have the same names as in the linter of [GDScript-formatter](https://github.com/GDQuest/GDScript-formatter), by GDQuest, and accept a little more: accented letters, and `PascalCase` for a variable or a constant that holds a class. A leading `_` is fine, except for classes and enum members.

A new name can break, without an error, code that reaches a member by its name. So these rules skip a function, a signal, a class variable or an enum member whose exact name is also a whole string in a script, like `get("Speed")`, or is set in a scene. They also skip a public member declared by several classes that extend the same class of the project, or that are in the same file: `shape.name` may read any of them.

### function-name

Functions are written in `snake_case`, like those of Godot. Lambdas are not checked. When a scene connects a signal to the function, change the name there too.

```gdscript
# Bad
func DoIt():
	pass
# Good
func do_it():
	pass
```

### class-name

The name after `class_name` is written in `PascalCase`, so that it does not look like a variable. Inner classes have their own rule, [inner-class-name](#inner-class-name).

```gdscript
# Bad
class_name my_city
# Good
class_name MyCity
```

### signal-name

Signals are written in `snake_case`.

```gdscript
# Bad
signal Finished
# Good
signal finished
```

### variable-name

Variables are written in `snake_case`. A variable that holds a class, an enum or a scene may also be in `PascalCase`: `preload(...)`, `load(...)`, or a path like `Enums.Direction`.

```gdscript
# Bad
var myCity = 1
# Good
var my_city = 1
```

### function-argument-name

Function arguments are written in `snake_case`. Arguments of `_init`, lambdas and signals are not checked, nor is `...rest`.

```gdscript
# Bad
func f(City):
	print(City)
# Good
func f(city):
	print(city)
```

### loop-variable-name

The variable of a `for` is written in `snake_case`. A name made only of `_`, like `__`, is fine here and in every naming rule.

```gdscript
# Bad
func f(cities):
	for City in cities:
		print(City)
# Good
func f(cities):
	for city in cities:
		print(city)
```

### enum-name

Named enums are written in `PascalCase`, with or without a leading `_`.

```gdscript
# Bad
enum state { IDLE }
# Good
enum State { IDLE }
```

### enum-member-name

Enum members are written in `CONSTANT_CASE`.

```gdscript
# Bad
enum State { idle }
# Good
enum State { IDLE }
```

### constant-name

Constants are written in `CONSTANT_CASE`. A constant that holds a class, an enum or a scene may also be in `PascalCase`: `preload(...)`, or a path like `Enums.Direction`.

```gdscript
# Bad
const maximum = 1
# Good
const MAXIMUM = 1
```

## Structure

These seven rules also take their names from the GDQuest linter, with fewer false alarms.

### comparison-with-itself

`x == x` always gives the same answer, so one of the two sides is wrong. To test for `NAN`, use `is_nan(x)`. Comparisons that contain a call are not reported: `g() == g()` can change.

```gdscript
# Bad
func f(x):
	var same = x == x
# Good
func f(x, y):
	var same = x == y
```

### duplicated-load

*Not in tests.* The same path is given twice to `load` or `preload` in one file. Renaming the file then means fixing several lines. Keep the resource in a constant. If that file loads this one too, like a menu and a level that lead to each other, two `preload` would break both: keep only the path in the constant, and call `load(PATH)`.

```gdscript
# Bad
func f():
	var a = load("res://a.tres")
	var b = load("res://a.tres")
# Good
const A := preload("res://a.tres")
func f():
	var a = A
	var b = A
```

### no-else-return

After a `return`, `else` and `elif` only add indentation. Remove the `else`, or turn the `elif` into an `if`. An alert appears only when every branch above ends with `return`. A chain of three returning branches or more is left alone: it reads like a `match`.

```gdscript
# Bad
func f(a):
	if a:
		return 1
	else:
		return 2
# Good
func f(a):
	if a:
		return 1
	return 2
```

### private-access

*Not in tests.* A member that starts with `_` is private to its class, and using it from elsewhere breaks when that class changes. Call a public method, or drop the `_`. Another object of the same class is fine when the code shows its type: `other: City`, `City.new()`, `other as City`, an item of an `Array[City]`, or the inside of `if other is City:`. A file may also use the private members of its own inner classes.

```gdscript
# Bad
func f(city):
	city._grow()
# Good
func f(city):
	city.grow()
```

### standalone-expression

A value or an operation alone on its line does nothing. It is often `==` typed instead of `=`. For a comment, use `#` rather than a string. An expression alone in a loop is not reported: a benchmark measures it.

```gdscript
# Bad
func f(a):
	a == 1
# Good
func f(a):
	a = 1
```

### unnecessary-pass

`pass` fills an empty block. Next to another statement, or a second `pass`, it is useless: delete it. The `pass` at the end of a lambda, before a `,` or a `\`, is not reported: Godot needs it to find the end.

```gdscript
# Bad
func f():
	pass
	print(1)
# Good
func f():
	print(1)
```

### unused-argument

A parameter that is never read misleads whoever calls the function. Rename it `_name`, or remove it if you write every call: the message says so when it is sure. An override or a function given to `connect` needs all its parameters. A function whose body is only `pass` is skipped. So is one that only returns a constant when another function has the same name, as in a base class, and one under `@warning_ignore("unused_parameter")`.

```gdscript
# Bad
func f(a):
	print()
# Good
func f(_a):
	print()
```

## Common mistakes

### size-zero

`size() == 0`, `size() > 0` and their variants are clearer with `is_empty()`. Other comparisons, like `size() > 1`, are fine. Nothing is reported when your project declares a `size()` of its own. *Fixed by `--fix`.* It assumes `size()` is the one of an array, a dictionary or a packed array.

```gdscript
# Bad
func f(items):
	var nothing = items.size() == 0
# Good
func f(items):
	var nothing = items.is_empty()
```

### self-assignment

`x = x` does nothing. Another name was probably meant, often `self.x = x`. Only variables of the same script without a setter are reported: `value = value` is the usual way to run a setter again.

```gdscript
# Bad
func f(city):
	city = city
# Good
var city
func f(new_city):
	city = new_city
```

### duplicate-match-pattern

Godot accepts the same pattern twice in a `match`, but the second branch never runs. A pattern may come back after a branch with `when`. Patterns with `var` are not checked.

```gdscript
# Bad
func f(x):
	match x:
		1:
			print("a")
		1:
			print("b")
# Good
func f(x):
	match x:
		1:
			print("a")
		2:
			print("b")
```

### duplicate-condition

An `elif` that repeats an earlier condition never runs. Conditions with a call or an `await` are not checked, because their answer can change.

```gdscript
# Bad
func f(a):
	if a == 1:
		print("a")
	elif a == 1:
		print("b")
# Good
func f(a):
	if a == 1:
		print("a")
	elif a == 2:
		print("b")
```

### in-keys

`k in d.keys()` copies every key into an array first. `k in d` gives the same answer. `for k in d.keys()` is fine: the copy lets you change `d` in the loop. Nothing is reported when your project declares a `keys()` of its own. *Fixed by `--fix`.* Not in the value of a `:=`.

```gdscript
# Bad
func f(k, d):
	var found = k in d.keys()
# Good
func f(k, d):
	var found = k in d
```

### modified-while-iterating

Removing from or inserting into a list while looping over it skips elements. Loop over a copy, or leave the loop right after the change. `append` and `push_back` are allowed.

```gdscript
# Bad
func f(units):
	for unit in units:
		units.erase(unit)
# Good
func f(units):
	for unit in units.duplicate():
		units.erase(unit)
```

### ignored-result

Methods like `strip_edges`, `replace`, `duplicate`, `filter` or `lerp` return a new value and leave the original untouched. Alone on a line, they do nothing. A method name that your project also declares is not reported.

```gdscript
# Bad
func f(s: String):
	s.strip_edges()
# Good
func f(s: String):
	s = s.strip_edges()
```

### map-for-side-effect

`map()` alone on its line builds an array and throws it away. Write a `for` loop. The rule stays silent if your project declares its own `map` function.

```gdscript
# Bad
func f(items):
	items.map(print)
# Good
func f(items):
	for item in items:
		print(item)
```

### format-arguments

A format string with the wrong number of values shows up broken in the game. So does a lone `%`, which must be written `%%`. Values are counted only when they are in an array `[...]`.

```gdscript
# Bad
func f(a):
	var text = "%s and %s" % [a]
# Good
func f(a, b):
	var text = "%s and %s" % [a, b]
```

### loop-variable-overwrite

Writing to the variable of a `for` does not change the list, so the value is lost. Write to the list by index, or use a `while` if the loop counts and you want to choose the next number. No alert if the variable is read again later in the loop.

```gdscript
# Bad
func f(names):
	for name in names:
		name = "x"
# Good
func f(names):
	for i in names.size():
		names[i] = "x"
```

### non-strict-sort-comparator

`sort_custom` expects "strictly before". With `<=`, `>=` or a random number, the order becomes inconsistent. `<=` is fine under `if a.x != b.x`. Only lambdas written in the call are checked.

```gdscript
# Bad
func f(items):
	items.sort_custom(func(a, b): return a <= b)
# Good
func f(items):
	items.sort_custom(func(a, b): return a < b)
```

### nan-comparison

`NAN` is equal to nothing, not even itself, so the comparison gives the same answer for every `x`. Use `is_nan(x)`, or `not is_nan(x)` for `!=`.

```gdscript
# Bad
func f(x):
	var bad = x == NAN
# Good
func f(x):
	var bad = is_nan(x)
```

### collapsible-else-if

An `else` that only holds an `if` is an `elif` with extra indentation. When every branch above ends with `return`, [no-else-return](#no-else-return) reports it instead. No alert if a comment labels the `else`, on its line or just above, or if the `if` side also holds only an `if`: the two cases then read side by side.

```gdscript
# Bad
func f(a, b):
	if a:
		print("a")
	else:
		if b:
			print("b")
# Good
func f(a, b):
	if a:
		print("a")
	elif b:
		print("b")
```

### needless-bool

`true if c else false` repeats the condition, and so does `if c: return true else: return false`. Use the condition itself, or `not (...)` around it: without the parentheses, `not a and b` means `(not a) and b`. No alert when the condition may not be a boolean. *Fixed by `--fix`.* Not when the condition is a call, nor for the value of a `:=`.

```gdscript
# Bad
func f(a):
	var big = true if a > 1 else false
# Good
func f(a):
	var big = a > 1
```

### identical-branches

Both sides do the same thing: the condition is useless, or one side is wrong. This covers ternaries and `if`/`else`. Chains with an `elif` are skipped here, see [identical-elif](#identical-elif).

```gdscript
# Bad
func f(c, x):
	var a = x if c else x
# Good
func f(c, x, y):
	var a = x if c else y
```

### range-zero-start

`range(0, n)` is `range(n)`. With a step, as in `range(0, n, 2)`, the zero is needed. Next to a `range(a, b)` in the same function, it lines up with the other start and is not reported. *Fixed by `--fix`.*

```gdscript
# Bad
func f(n):
	for i in range(0, n):
		print(i)
# Good
func f(n):
	for i in range(n):
		print(i)
```

### repeated-string

*Off by default. Not in tests.* The same lowercase word is compared or searched for in three files or more. A typo in one of them goes unnoticed until you play. Put the word in a constant: as soon as one holds it, the alert goes away. Each word is reported once, in the first file. The files may mean different things by it: then leave it. Looking for a part of a `String`, as in `"offset" in title`, does not count.

```gdscript
# file: b.gd
func f(kind):
	var a = kind == "mine"
# file: c.gd
func f(kind):
	var a = kind == "mine"
# Bad
func f(kind):
	var a = kind == "mine"
# Good
func f(kind):
	var a = kind == Kinds.MINE
```

### too-many-arguments

With more than six parameters, nobody can read a call. Group the ones that belong together in a small class. Those with a default value do not count. `_init` is skipped, as it often only fills the fields of such a class. So are virtual methods like `_log_error`, functions connected to a signal in the same file or in a scene, and functions that override one of the project: their parameters are chosen elsewhere.

```gdscript
# Bad
func f(_a, _b, _c, _d, _e, _f, _g):
	pass
# Good
func f(_options: Options):
	pass
```

## Conventions

Some of these rules need to know your project. They read `gdrigor.toml`:

```toml
enable = ["global-random", "unseeded-rng", "button-without-focus-none", "undocumented-script"]
names = ["items.gd"]
palette = "theme_colors.gd"
spacings = "SPACINGS"
user-root = "SaveData.root()"
min-font-size = 14

[banned-words]
bug = "problem"
```

| Key | Meaning | Rule |
| --- | --- | --- |
| `enable` | rules that are off by default | [global-random](#global-random), [unseeded-rng](#unseeded-rng), [button-without-focus-none](#button-without-focus-none), [undocumented-script](#undocumented-script), [find-child-unowned](#find-child-unowned), [repeated-string](#repeated-string), [variant-dictionary-value](#variant-dictionary-value), [explicit-variant](#explicit-variant), [two-bool-parameters](#two-bool-parameters) |
| `check-function` | the function your tests call to check a result | [the rules about tests](#tests) |
| `names` | scripts whose text constants are the names used by your game | [copied-name](#copied-name) |
| `palette` | the script that holds your UI colors | [copied-color](#copied-color), [off-scale-spacing](#off-scale-spacing) |
| `spacings` | the constant of `palette` that lists the allowed spacings | [off-scale-spacing](#off-scale-spacing) |
| `user-root` | the expression to use instead of `user://` | [hardcoded-user-path](#hardcoded-user-path) |
| `min-font-size` | the smallest font size allowed, in pixels | [small-font](#small-font) |
| `[banned-words]` | `word = "better word"`, one per line | [banned-word](#banned-word) |

Script paths are relative to `project.godot`. Without its key, a rule reports nothing. The examples use the settings above.

[unconditional-redraw](#unconditional-redraw), [missing-res-path](#missing-res-path) and [missing-uid](#missing-uid) need no setting.

### global-random

*Off by default.* `randf()`, `randi()`, `randomize()`, `shuffle()` and `pick_random()` use the global random generator, so a game cannot be replayed from a seed. Draw from your own `RandomNumberGenerator`.

```gdscript
# Bad
func f():
	var a = randf()
# Good
func f(rng: RandomNumberGenerator):
	var a = rng.randf()
```

### copied-name

*Needs `names`. Not in tests.* A text is typed by hand although a constant of a `names` script holds it. A typo goes unnoticed until you play. Only tests on a text are checked: `==`, `!=`, `in`, `has()` and `match`.

```gdscript
# file: items.gd
const SWORD := "sword"
# Bad
func f(kind):
	var a = kind == "sword"
# Good
func f(kind):
	var a = kind == Items.SWORD
```

### unseeded-rng

*Off by default. Not in tests.* In Godot 4 a new generator starts with a random seed, so a game cannot be replayed. Set `.seed` or `.state`, or call `randomize()` if that is what you want. A class member declared with `.new()` is not reported.

```gdscript
# Bad
func f():
	var rng := RandomNumberGenerator.new()
# Good
func f():
	var rng := RandomNumberGenerator.new()
	rng.seed = 99
```

### copied-color

*Needs `palette`.* A color that already has a name in the palette is written out again. A change of theme would miss this copy. Use the constant.

```gdscript
# file: theme_colors.gd
const TEXT := Color(0.9, 0.8, 0.7)
# Bad
var color = Color(0.9, 0.8, 0.7)
# Good
var color = ThemeColors.TEXT
```

### off-scale-spacing

*Needs `palette` and `spacings`. Not in tests.* A separation or a margin is not in your list of spacings, so windows end up slightly different from one another. Pick a value from the list. Negative values and variables are not checked.

```gdscript
# file: theme_colors.gd
const SPACINGS: Array[int] = [0, 4, 8]
# Bad
func f(box):
	box.add_theme_constant_override("separation", 5)
# Good
func f(box):
	box.add_theme_constant_override("separation", 8)
```

### button-without-focus-none

*Off by default. Not in tests.* A button that can take focus captures Tab, Enter and Space, which your game may need. Set `focus_mode = Control.FOCUS_NONE`. The rule covers buttons and `HSlider` created by code, but not `CheckBox`. Leave it off if your menus are used with a keyboard or a gamepad.

```gdscript
# Bad
func f():
	var button := Button.new()
# Good
func f():
	var button := Button.new()
	button.focus_mode = Control.FOCUS_NONE
```

### banned-word

*Needs `[banned-words]`. Not in tests.* A text that players may read contains one of your banned words, alone or with a final `s`. The alert gives the better word. Logs, assertions, dictionary keys and single lowercase words are skipped.

```gdscript
# Bad
var text = "You found a bug"
# Good
var text = "You found a problem"
```

### hardcoded-user-path

*Needs `user-root`. Not in tests.* A `user://` path is written by hand, so a test run could overwrite the saves of the player. Start from `user-root`. The script that declares that class, comparisons and logs are skipped.

```gdscript
# Bad
const PATH := "user://options.cfg"
# Good
func f():
	var path = SaveData.root() + "options.cfg"
```

### small-font

*Needs `min-font-size`. Not in tests.* A font size below your minimum is hard to read. The rule checks numbers given to `add_theme_font_size_override`, `draw_string` and `draw_string_outline`.

```gdscript
# Bad
func f(label):
	label.add_theme_font_size_override("font_size", 12)
# Good
func f(label):
	label.add_theme_font_size_override("font_size", 14)
```

### unconditional-redraw

*Not in tests.* The script calls `queue_redraw()` when something changes, but also directly in `_process`, on every frame: the first calls are useless, and it redraws even when nothing changed. Remove the one in `_process`, or put it under an `if` or after an early `return`. Alone in the script, it is taken for an animation.

```gdscript
func select():
	queue_redraw()
# Bad
func _process(_delta):
	queue_redraw()
# Good
var changed := false
func _process(_delta):
	if changed:
		queue_redraw()
```

### missing-res-path

*Not in tests.* A complete `res://` path points to a file that does not exist, so loading it will fail. So does a path with the wrong case: it works on Windows and macOS until the game is exported. The autoloads, main scene, icon and splash image of `project.godot` are checked too, where no comment can silence an alert. Folders, texts with a space, paths built with `+`, `%` or `{}`, existence tests like `file_exists` and files about to be written are skipped. So is a path that the project tests or writes elsewhere, as in `if ResourceLoader.exists(path):` or `ResourceSaver.save(options, Paths.OPTIONS)`.

```gdscript
# Bad
var path = "res://missing.png"
# Good
var path = "res://project.godot"
```

### missing-uid

A script, or a shader named by a script, has no `.uid` file next to it. Godot would then lose its references when the file moves. Run `godot --headless --import` and commit the `.uid`. The rule stays silent if `project.godot` names a version older than 4.4, the first to write these files.

```gdscript
# Bad
extends Node
# Good
# (the same script, with its source.gd.uid file next to it)
extends Node
```

### undocumented-script

*Off by default. Not in tests.* A script has no `##` comment before its first declaration. One line that says what the file is for is enough, and the Godot editor shows it. A plain `#` comment does not count.

```gdscript
# Bad
extends Node
# The market.
# Good
## The market.
extends Node
```

## Godot

### objects-from-file

*Not in tests.* `str_to_var`, `bytes_to_var_with_objects`, `get_var(true)` and a `ConfigFile` can create an object from the data they read, and run its script. This matters when the data comes from someone else, such as a shared save file or the network. Read JSON, or use `bytes_to_var`. Fixed texts, `.cfg` files at a fixed path in `res://` or `user://`, and a text that starts as a value, like `"Color" + text`, are safe.

```gdscript
# Bad
func f(text):
	var a = str_to_var(text)
# Good
func f(text):
	var a = JSON.parse_string(text)
```

### load-user-resource

A resource in `user://` can contain a script, and `load` runs it. A shared save file could then run anything. Store JSON, or use `bytes_to_var`.

```gdscript
# Bad
func f():
	var a = load("user://a.tres")
# Good
func f():
	var a = load("res://a.tres")
```

### unchecked-file-open

*Not in tests.* `FileAccess.open` returns `null` when it fails, and using that result crashes. Test it first, with `== null`, `if file:` or `get_open_error()`. Reading a fixed `res://` path is fine: the file ships with the game, provided the export includes it. Godot only exports resources and what `include_filter` names, so `"res://notes.txt"` needs `*.txt` there.

```gdscript
# Bad
func f(path):
	var file := FileAccess.open(path, FileAccess.READ)
	file.get_as_text()
# Good
func f(path):
	var file := FileAccess.open(path, FileAccess.READ)
	if file == null:
		return
	file.get_as_text()
```

### await-killable-tween

`kill()` never emits `finished`, and never reaches a later `tween_callback` either. If it is called while `await tween.finished` waits, the rest of the function never runs. Run what follows where you kill the tween too, or await something else, such as a signal of your own.

A `kill()` followed by a new tween in the same function is not reported: the earlier call stops at its `await` for good, which is most often what you want. If other code waits for that call, it waits forever too. Nor is a `kill()` in another function that then sets a variable, starts a new tween or calls `queue_free()`: it seems to take care of the rest. Nor is a `kill()` that comes after `if tween.is_running(): return`: that tween is already over.

```gdscript
# Bad
var tween: Tween
func f():
	await tween.finished
func g():
	tween.kill()
# Good
signal move_ended
var tween: Tween
func f():
	tween.finished.connect(move_ended.emit)
	await move_ended
func g():
	tween.kill()
	move_ended.emit()
```

### tween-without-kill

A tween kept in a class variable is created again while the old one may still run. Both then animate at once. Kill the old one first. `_ready`, `_init` and `setup` are skipped, and so is a function that is only called once, by `_ready` or `_init`, a function that reads the old tween first, or a script that calls `kill` on it anywhere. No alert either when the old tween is surely over: a loop that waits for `tween.finished` at each turn, or a function connected to `tween.finished`. `create_tween().tween_property(...)` is not a tween but one of its steps, and is skipped.

```gdscript
# Bad
var tween: Tween
func f():
	tween = create_tween()
# Good
var tween: Tween
func f():
	if tween:
		tween.kill()
	tween = create_tween()
```

### unbound-tree-tween

A tween made with `get_tree().create_tween()` keeps running after its node is gone. Call `create_tween()` on the node, or add `.bind_node(node)`.

```gdscript
# Bad
func f():
	var tween := get_tree().create_tween()
# Good
func f():
	var tween := create_tween()
```

### await-in-process

`_process` and `_physics_process` are called again before an `await` inside them ends, so the waits pile up. Test a variable in an `if`, then change it before waiting, or call `set_process(false)`. The variable may also change in the function that you wait for. Waiting for the next frame is fine, since it ends before the next call, and so is a wait under `Input.is_action_just_pressed(...)`.

```gdscript
# Bad
signal finished
func _process(_delta):
	await finished
# Good
signal finished
var busy := false
func _process(_delta):
	if busy:
		return
	busy = true
	await finished
	busy = false
```

### load-in-process

`load` or `find_child` in `_process`, `_physics_process` or `_draw` repeats the same work on every frame. Do it once and keep the result. Two files cannot `preload` each other: in one of them, `load` in `_ready`. It is fine under an `if` that tests that the value is missing, or `Input.is_action_just_pressed(...)`. A computed path, like `load(queue.pop_front())`, is skipped: it may change each time.

```gdscript
# Bad
func _process(_delta):
	var a = load("res://a.tres")
# Good
const A := preload("res://a.tres")
func _process(_delta):
	var a = A
```

### typed-array-from-map

`map` returns an untyped `Array`, and storing it in an `Array[T]` fails at runtime. Use `target.assign(source.map(f))`. The rule stays silent if your project declares its own `map` function.

```gdscript
# Bad
func f(numbers):
	var a: Array[int] = numbers.map(absi)
# Good
func f(numbers):
	var a: Array[int] = []
	a.assign(numbers.map(absi))
```

### shallow-nested-copy

`duplicate()` only copies the first level. Writing deeper, as in `copy["a"]["b"]`, also changes the original. Use `duplicate(true)`. It is fine if the function replaces `copy["a"]` first, or every key in a loop over `copy` or `data`.

```gdscript
# Bad
func f(data):
	var copy = data.duplicate()
	copy["a"]["b"] = 1
# Good
func f(data):
	var copy = data.duplicate(true)
	copy["a"]["b"] = 1
```

### assert-with-side-effect

Release builds remove every `assert`, with the calls inside it. An action such as `erase`, `append` or `open` would no longer happen. Move it out of the `assert`. On a `String`, `erase` and `insert` return a new text and change nothing, so they are fine when that text is compared or read.

```gdscript
# Bad
func f(items):
	assert(items.erase(1))
# Good
func f(items):
	var erased = items.erase(1)
	assert(erased)
```

### string-signal-connect

A signal named by a string, as in `connect("pressed", ...)` or `emit_signal("finished")`, is only checked when the line runs. Write `button.pressed.connect(...)` and Godot can check it sooner. Signals made with `add_user_signal` are skipped: only a string can name them.

```gdscript
# Bad
func f(button):
	button.connect("pressed", print)
# Good
func f(button):
	button.pressed.connect(print)
```

### fragile-node-path

A node path with `..`, or one that starts at `/root/`, breaks as soon as the scene tree changes. Use an `@export` or a signal. Paths to autoloads are fine.

```gdscript
# Bad
func f():
	var a = get_node("../Game")
# Good
func f():
	var a = get_node("Box")
```

### find-child-unowned

*Off by default.* By default, `find_child` and `find_children` skip nodes created by code. Write the last argument, `owned`, to show what you want: `false` finds them too.

```gdscript
# Bad
func f(node):
	node.find_child("A")
# Good
func f(node):
	node.find_child("A", true, false)
```

### shared-resource-mutation

A loaded resource is shared by everyone who loads it, so changing one of its properties changes it everywhere. Call `duplicate()` first. Scripts and scenes are skipped, and so are a load with a cache mode and a resource that the function gives to `ResourceSaver.save`. Only a path written in this file counts: a computed path, or one in `user://`, may lead to a document of the player, which you change on purpose.

```gdscript
# Bad
func f():
	var style = load("res://button.tres")
	style.bg_color = Color.RED
# Good
func f():
	var style = load("res://button.tres").duplicate()
	style.bg_color = Color.RED
```

### allocation-in-draw

A `StyleBox`, a font or a texture is created in `_process` or `_physics_process`, then thrown away on every frame. Create it once and keep it. In `_draw`, which only runs after `queue_redraw()`, only a loop that creates one at each turn is reported. It is fine under an `if` that tests that the value is missing, or `Input.is_action_just_pressed(...)`.

```gdscript
# Bad
func _draw():
	for i in 9:
		var style := StyleBoxFlat.new()
		draw_style_box(style, Rect2(i * 20, 0, 16, 16))
# Good
var style := StyleBoxFlat.new()
func _draw():
	for i in 9:
		draw_style_box(style, Rect2(i * 20, 0, 16, 16))
```

### await-in-live-iteration

*Not in tests.* During an `await`, other code can remove elements from the list you are looping over, and the loop then skips some. Loop over a copy, and check that each element is still valid. Local variables and constants are skipped, and so are a loop that ends right after the `await` and a list from which the game never removes anything. `clear()` does not count: the loop then ends.

```gdscript
func lose(unit):
	units.erase(unit)
# Bad
var units := []
func f():
	for unit in units:
		await animate(unit)
# Good
var units := []
func f():
	for unit in units.duplicate():
		await animate(unit)
```

### regex-in-loop

*Not in tests.* A fixed pattern is compiled inside a loop, or on every frame. Compile it once, before.

```gdscript
# Bad
func f(lines):
	for line in lines:
		var regex := RegEx.create_from_string("a")
# Good
func f(lines):
	var regex := RegEx.create_from_string("a")
	for line in lines:
		print(regex.search(line))
```

### unchecked-regex-match

`search` returns `null` when nothing matches, and using that result crashes. Keep it in a variable and test it. The rule stays silent if the project declares its own `search` function.

```gdscript
# Bad
func f(regex, text):
	var a = regex.search(text).get_string()
# Good
func f(regex, text):
	var found = regex.search(text)
	if found:
		print(found.get_string())
```

### invalid-regex

A fixed pattern is malformed: an unclosed parenthesis or bracket, or a `*` with nothing to repeat. Godot only says so when the line runs.

```gdscript
# Bad
func f():
	var regex := RegEx.create_from_string("(a")
# Good
func f():
	var regex := RegEx.create_from_string("(a)")
```

### misplaced-doc-comment

Godot attaches a `##` block only to the declaration on the next line. If a blank line, a `#` comment or an `@export_group` comes between them, or if the block sits between an annotation and its declaration, the documentation is lost. Move it right above the declaration and its annotations. If it is the title of a section, write `#`. The first block of the file documents the script and is always fine.

To ignore an alert, put the ignore comment above the `##` block, never below it.

```gdscript
var stock := 0

# Bad
## The price.
# fmt: off
const PRICE := 3
# Good
# fmt: off
## The price.
const PRICE := 3
```

### await-emitted-signal

`await` only hears signals emitted after it starts. After `s.emit()`, `await s` can wait forever. Emit with `emit.call_deferred()`. No alert if the signal is emitted inside a branch, or if another call comes between the two lines.

```gdscript
# Bad
func f():
	finished.emit()
	await finished
# Good
func f():
	finished.emit.call_deferred()
	await finished
```

### use-after-free

`free()` destroys the object at once, so using it later in the same block crashes. Read what you need first, or call `queue_free()`, which waits for the end of the frame. Tests like `is_instance_valid(node)` and `node == null` are fine, and so is what runs under `if is_instance_valid(node):`.

```gdscript
# Bad
func f(node: Node):
	node.free()
	print(node.name)
# Good
func f(node: Node):
	print(node.name)
	node.free()
```

### repeated-lambda-connect

*Not in tests.* Every lambda is a new `Callable`. Connecting one in a function that runs several times adds a connection on each call, without an error, and the code then runs twice, three times, and so on.

A function is assumed to run several times from its name: `refresh`, `update_panel`, `show`, `open`, `set_...`, `_on_...`, `_process`, `_input` and the like. Connect in `_ready`, when you create the emitter, or with `CONNECT_ONE_SHOT`. An emitter created in the function is fine, and so is one received as a parameter of `_on_...`. `set_up_...` and `_on_ready` are taken to run once.

```gdscript
# Bad
func refresh(button: Button):
	button.pressed.connect(func(): choose(1))
# Good
func refresh():
	var button := Button.new()
	button.focus_mode = Control.FOCUS_NONE
	button.pressed.connect(func(): choose(1))
```

### remove-child-without-free

After `remove_child(node)`, a node that nothing holds stays in memory until the game closes. Call `queue_free()` on it. If the script also keeps its children in a list, clear that list too: reading a freed node is an error. No alert if the node is used afterwards or stored somewhere, or if the script adds nodes kept in a member, as in `add_child(_pages[i])`: the removed one may be one of them. Those added in `_ready`, `_init` or `_enter_tree` do not count.

```gdscript
# Bad
func clear():
	for child in get_children():
		remove_child(child)
# Good
func clear():
	for child in get_children():
		remove_child(child)
		child.queue_free()
```

### call-by-literal-name

Nothing checks a method name written as a string in `call`, `call_deferred`, `callv` or `has_method`, so a typo goes unnoticed until the line runs. Call the method directly, or through `method.call_deferred()`. Instead of `has_method`, give the object a type and test it with `is`. `has_method` is fine when no script of the project has this method, since a plugin may bring it, and when several unrelated scripts have it, since no single type covers them. When `project.godot` turns unsafe method access into an error, only calls on `self` are reported: `x.method()` may not compile.

On a `Callable`, `call("text")` passes a value and is fine. If gdrigor cannot see that the object is a `Callable`, declare its type. A name that no variable bears, as in `emit_signal.call_deferred("finished")`, is a method and is fine too, but `finished.emit.call_deferred()` is better: Godot can check it.

```gdscript
# Bad
func f():
	call_deferred("refresh")
# Good
func f():
	refresh.call_deferred()
```

### inexact-float-equality

Numbers like `0.1` or `1.1` have no exact binary form, so a computed value is often very slightly different and `==` fails. Use `is_equal_approx`. Exact numbers like `0.0`, `0.5` or `1.75` are fine, and so are those below `0.00001`, too small for `is_equal_approx`.

```gdscript
# Bad
func f(x: float):
	return x == 1.1
# Good
func f(x: float):
	return is_equal_approx(x, 1.1)
```

### missing-signal-method

A scene connects a signal to an `_on_...` method that the script of the receiving node does not have, so Godot prints an error when the signal fires, and nothing happens. Only `_on_...` names are checked: the engine has no such method. The alert is on the script, where a comment can silence it, and names the scene and its line. A script written inside a scene is reported in the scene. The rule stays silent when it cannot read something: a C# script, a parent that is not found, an inner class, an extension, an excluded scene, a linked folder anywhere in the project, a uid that no script has, or when a script that extends this one has the method.

```gdscript
# file: level.tscn
[gd_scene format=3]
[ext_resource type="Script" path="res://source.gd" id="1"]
[node name="Level" type="Node"]
script = ExtResource("1")
[node name="Timer" type="Timer" parent="."]
[connection signal="timeout" from="Timer" to="." method="_on_timeout"]
# Bad
extends Node
# Good
extends Node
func _on_timeout():
	pass
```

### missing-node-path

A `$Path`, `%Name` or `get_node("Path")` that none of the scenes using the script has: it gives `null` at run time. A script used by several scenes is reported only when the node is missing from all of them, and from those of the scripts that extend it. The rule stays silent when it cannot tell: no scene uses the script, code or a `.tres` may put it on another node, a `@tool` script, a path asked about with `has_node` or `get_node_or_null`, a name that code may give to a node or a node it may move there, a scene it cannot read (a `.scn`, a linked folder), or a `set_script` anywhere with a script that is not written in full.

```gdscript
# file: level.tscn
[gd_scene format=3]
[ext_resource type="Script" path="res://source.gd" id="1"]
[node name="Level" type="Node"]
script = ExtResource("1")
[node name="Title" type="Label" parent="."]
# Bad
func _ready():
	$Titel.show()
# Good
func _ready():
	$Title.show()
```

## Typing

With types, Godot finds mistakes before you play. One mistake gives one alert, from the most precise rule.

Take care when you add a type: an untyped container cannot be assigned to a typed one, and `as Array[int]` fails too. Give the source a type, or copy with `target.assign(source)`.

Virtual methods of Godot, like `_get_property_list` or `_can_drop_data`, keep the signature that the engine imposes. They are not reported. Neither are the parameters of a lambda given to a call, as in `list.sort_custom(func(a: Dictionary, b: Dictionary): ...)`: give `list` a type first.

Parsed JSON has no content type, so a bare `Dictionary` or `Array` is fine there: for the result of `JSON.parse_string`, for `json.data`, and for any value tested with `is`. What a function gives to `JSON.stringify` or `store_var` is fine too. Test the value, because a damaged file gives `null`:

```gdscript
func load_game(text: String) -> void:
	var parsed: Variant = JSON.parse_string(text)
	if not parsed is Dictionary:
		return
	var data: Dictionary = parsed
	gold = data.get("gold", 0)
```

Code that turns an object into a dictionary and back, to save it, is not reported either. gdrigor recognizes a static function that returns its own class, and a `return {...}` where each value is the field of the same name: `x`, `self.x`, `x.duplicate()`, `x.to_dict()` or `x.map(...)`. [well_typed.gd](src/rules/typing/well_typed.gd) is a complete example.

```gdscript
func to_dict() -> Dictionary:
	return {"name": name, "leader": leader.to_dict()}


static func from_dict(data: Dictionary) -> Team:
	var team := Team.new()
	team.name = data["name"]
	team.leader = Player.from_dict(data["leader"])
	return team
```

### untyped-array

An `Array` without an element type accepts anything, and the mistake appears far from its cause. This includes `:=` and `const` with a literal, and `Array[Variant]`. `...rest: Array` is fine, since Godot does not let you type it, and so is `for row: Array in rows`: a typed `row` would refuse the untyped arrays of the list. The same goes for a `Dictionary`.

For numbers, choose between `int` and `float`: in an `Array[int]`, `a[0] += 0.1` changes nothing and raises no error. The same goes for the values of a `Dictionary`.

Once typed, a parameter or a member refuses an untyped value at run time. Type the source too, or copy the value with `typed.assign(untyped)`. A function does the same: with `-> Array[City]`, `var list = []` then `return list` fails, so type `list` too.

The arrays of a mesh are fine, since Godot wants a bare `Array` there: a variable resized to `Mesh.ARRAY_MAX`, or the result of `surface_get_arrays`.

```gdscript
# Bad
var cities: Array = []
var ranks := [1, 2]
# Good
var cities: Array[City] = []
var ranks: Array[int] = [1, 2]
```

### untyped-dictionary

A `Dictionary` without key and value types accepts anything. This includes `:=` and `const` with a literal. Results of engine methods like `get_property_list` or `intersect_ray` are fine, and so is the parameter of a function named `deserialize`, `from_dict`, `from_json`, `set_config` or `load_...`: it reads data that has no types yet.

Godot has typed dictionaries since 4.4: no rule asks for them when `config/features` in `project.godot` names an older version.

```gdscript
# Bad
var prices := {}
# Good
var prices: Dictionary[String, int] = {}
```

### variant-dictionary-value

*Off by default.* `Dictionary[K, Variant]` only types the keys. If the values have different types, it is really an object: write a small class.

```gdscript
# Bad
var city: Dictionary[String, Variant]
# Good
var city: City
```

### untyped-nested-container

In `Array[Array]`, `Array[Dictionary]` or `Dictionary[K, Array]`, the inner content has no type, and Godot refuses `Array[Array[int]]`. Write a small class for the element, or use a packed array like `PackedInt32Array`. Each type is reported once per file, since the same class replaces it everywhere. Results of engine methods like `intersect_shape` are fine, also when a function returns them as they are. So is what a function that saves data builds, such as `to_dict`.

```gdscript
# Bad
var fights: Array[Array] = []
# Good
var fights: Array[Fight] = []
```

### explicit-variant

*Off by default.* `Variant` turns type checks off: write the real type. No alert when the type really varies: a value tested with `is`, `typeof`, `is_instance_valid` or `== null`, one that can be `null`, one that comes from another `Variant` or is compared with one, or the result of a call that returns a `Variant`, like `d.get(k)` or `JSON.parse_string(t)`. A loop variable is reported only when the type of the list is known. A return type is reported only when every `return` gives the same type, and no other function has this name. Parameters are not reported: only the callers know what they receive.

```gdscript
# Bad
var goal: Variant = plan[4]
# Good
var goal: Vector2i = plan.goal
```

### dictionary-return

`return {...}` with at least two fixed keys is an object in disguise, and a misspelled key goes unnoticed until you play. Return a small class. A real table with a precise type, like `-> Dictionary[String, int]`, is fine. So are saved data, as for [dictionary-as-object](#dictionary-as-object), and a method that overrides one declared `-> Dictionary`, since Godot refuses a class there.

```gdscript
# Bad
func loot():
	return {"gold": 3, "owner": "us"}
# Good
func loot() -> Loot:
	return Loot.new(3, "us")
```

### tuple-return

With `return [a, b]`, the caller must remember what each position means. Return a small class. The rule covers two to four values. If it is a real list, declare it: `-> Array[int]`. Virtual methods are skipped, since Godot chooses what they return. So is a function whose result is stored in a dictionary, like `{"range": bounds()}`: it is often saved with it.

```gdscript
# Bad
func fight():
	return [losses, turns]
# Good
func fight() -> FightResult:
	return FightResult.new(losses, turns)
```

### parameter-read-by-keys

A parameter without a precise type is read through at least two fixed keys, like `p["x"]` or `p.get("x")`. Nothing checks these keys. Make it a small class. A function connected to a signal that your project does not declare is skipped: the engine or a plugin chose the keys.

Data from outside is skipped too: when most of the keys may be missing, as in `p.get("x", 0)`, and in functions named `deserialize`, `from_dict`, `from_json`, `set_config` or `load_...`. So is a lambda that compares two elements, as for `sort_custom`: type the list first. So is an override whose parent types the parameter: change the parent. So is a parameter that the function also uses whole, as in `save(p)`, `p.has("x")` or `p.duplicate()`: other code needs the dictionary.

```gdscript
# Bad
func f(result: Dictionary):
	print(result["losses"], result["turns"])
# Good
func f(result: FightResult):
	print(result.losses, result.turns)
```

### dictionary-as-object

*Not in tests.* A dictionary literal with two fixed text keys or more is an object in disguise. Write a small class, or declare a precise type if it is a real table: `Dictionary[String, int]`. Constants and keys that could not be field names, like `"2"` or `"a b"`, are fine. So is a dictionary given to a function that your project does not declare, like `text.format({...})`, or to `JSON.stringify` and `store_var` through a variable, a list or the function that builds it: the engine chose that format. In a file that calls one of these two, what a function returns as a `Dictionary` is fine as well. In a list of similar objects, only the first one is reported.

Saved data is fine too: what a function named `serialize`, `to_dict`, `get_config` or `save_...` writes, and any dictionary with a `var_to_str(...)` value. So is one whose keys are read in a loop, here or by the function it is given to, like `for key in params: material.set_shader_parameter(key, params[key])`. A function that declares its parameter as a `Dictionary`, or calls `has` or `erase` on it, accepts nothing else: change that parameter first. And a function that returns a `Dictionary` may add optional keys to it under an `if`.

```gdscript
# Bad
var offer = {"from": 1, "kind": "peace"}
# Good
var offer := Offer.new(1, "peace")
```

### int-constants-as-enum

Three constants or more in a row count 0, 1, 2. As an enum, they become a type that Godot checks. If other files read them (`Map.SEA`), leave the enum without a name, `enum {SEA, PLAIN, FOREST}`, or write `Map.Terrain.SEA` there. Keep the same values, as save files may contain them, and do not reuse the name of a Godot class.

```gdscript
# Bad
const SEA := 0
const PLAIN := 1
const FOREST := 2
# Good
enum Terrain {SEA, PLAIN, FOREST}
```

### two-bool-parameters

*Off by default.* With two boolean parameters, `f(true, false)` says nothing to the reader, and swapping them gives no error. Use an enum, or one function per case.

```gdscript
# Bad
func choose(center := false, sound := true):
	pass
# Good
func choose(mode: Mode):
	pass
```

## Quality

The first three rules look at each function and each lambda on its own, and report the `func` line. To ignore an alert, put the comment above the `##` block of the function, or at the end of its signature.

### function-too-long

A function has more than 80 lines, blank ones aside, and no longer fits on a screen. Move parts of it into functions with clear names. The inside of a multi-line array or dictionary does not count, unless it contains a lambda.

```gdscript excerpt
# Bad
func play_turn():
	# ... 90 lines ...
	pass
# Good
func play_turn():
	harvest()
	feed()
```

### too-complex

A function has a cyclomatic complexity above 15, so it has too many cases to test. The count starts at 1 and adds 1 for each `if`, `elif`, `for` and `while`, and for each `match` branch after the first. `and`, `or` and ternaries do not count. Split the function, or replace branches with a table.

```gdscript excerpt
# Bad
func price(item):
	if item == "wheat":
		return 1
	elif item == "iron":
		return 3
	# ... fifteen more `elif` ...
# Good
const PRICES: Dictionary[String, int] = {"wheat": 1, "iron": 3}

func price(item):
	return PRICES[item]
```

### deep-nesting

More than four `if`, `for`, `while` or `match` blocks sit inside one another. Leave early with `return` or `continue`, or extract a function. There is one alert per function, and it names the deepest line.

```gdscript
# Bad
func f():
	for row in rows:
		if row:
			for cell in row:
				if cell:
					if cell.ok:
						play(cell)
# Good
func f():
	for row in rows:
		if not row:
			continue
		for cell in row:
			if cell and cell.ok:
				play(cell)
```

### file-too-long

A script of more than 1000 lines mixes several topics. Move one of them to another script. To ignore this alert, use `ignore-file`.

```gdscript excerpt
# Bad
# main.gd: 3000 lines
# Good
# main.gd, inventory.gd, shop.gd
```

### identical-elif

Two neighboring branches of an `if`/`elif` have the same body. Join their conditions with `or`. If you keep them apart on purpose, a comment in one of the branches is enough to silence the rule. Branches that only hold `pass` or `return null` are fine.

```gdscript
# Bad
func f(a, b):
	if a:
		g()
	elif b:
		g()
# Good
func f(a, b):
	if a or b:
		g()
```

### commented-out-code

Code in a comment goes stale because nobody runs it. Delete it: git remembers. A block is reported only when all of it is code, so an example introduced by a sentence like `Usage:` is fine, and so is a formula like `x = 1` or `f(x) = 3 * x`. Comments at the end of a line, `##` and `#region` are skipped.

```gdscript
# Bad
#world.advance()
# Good
# `play_turn` advances the world.
```

### inner-class-name

Inner classes, declared with `class`, are written in `PascalCase`. A leading `_` is fine.

```gdscript
# Bad
class my_city:
	pass
# Good
class MyCity:
	pass
```

### collapsible-if

An `if` that only holds another `if` is easier to read as one, with `and`. Put parentheses around an `or` or a ternary. No alert if one of them has an `else` or an `elif`, or if there is a comment between the two.

```gdscript
# Bad
func f(a, b):
	if a:
		if b:
			g()
# Good
func f(a, b):
	if a and b:
		g()
```

### negated-comparison

`not (a == b)` is `a != b`, and `not (a != b)` is `a == b`. `<` and `>` are not reported, because with `NAN` the opposite comparison is not the negation.

```gdscript
# Bad
func f(a, b):
	return not (a == b)
# Good
func f(a, b):
	return a != b
```

### non-augmented-assignment

`a = a + 1` is `a += 1`. The same goes for `-`, `*`, `/` and `%`. Only numbers are reported: on an array, `+=` changes the original instead of making a copy. *Fixed by `--fix`.*

```gdscript
# Bad
func f():
	total = total + 1
# Good
func f():
	total += 1
```

### has-then-index

`d[k] if d.has(k) else x` looks the key up twice. Use `d.get(k, x)`. It returns a `Variant`, so write the type on the left instead of `:=`. Only defaults that are a literal or a name are reported, because `get` always evaluates its default.

```gdscript
# Bad
func f(d: Dictionary[String, int]):
	var stock := d["gold"] if d.has("gold") else 0
	return stock
# Good
func f(d: Dictionary[String, int]):
	var stock: int = d.get("gold", 0)
	return stock
```

### nested-ternary

A ternary directly inside another is hard to read. Use an `if`, a `match`, or a variable in between. A ternary passed to a call or stored in a table does not count.

```gdscript
# Bad
func f(a, b):
	return 1 if a else 2 if b else 3
# Good
func f(a, b):
	if a:
		return 1
	return 2 if b else 3
```

### unknown-doc-param

The `##` documentation of a function or a signal mentions `[param x]`, but there is no parameter `x`. It was probably renamed. For a piece of code, like `a.size() - 1`, write `[code]` instead. The alert is on the declaration.

```gdscript
# Bad
## Pays [param cost].
func pay(price):
	pass
# Good
## Pays [param price].
func pay(price):
	pass
```

## Unused code

The rules about unused declarations count how often each name is written in the whole project: in code, in strings, in scenes, resources, `.cfg` files and `project.godot`.

They compare names, not types, and stay silent when in doubt. If two functions share a name and only one is used, nothing is reported. The same goes for a name that appears in a string, since `call("name")` could use it, for functions that Godot calls itself, like `_ready`, for `test_...` functions in test files, and for `@export` variables.

Before you delete something, search for it in what gdrigor does not read, such as build scripts and folders that are symbolic links. Then run gdrigor again: what only served the deleted code now shows up.

### unused-function

Nothing calls this function, in the game or in its tests. A function that only calls itself counts as unused. Delete it.

In a project that calls `load_resource_pack`, the code loaded at run time may call the functions of the autoloads: they are skipped, unless their name starts with `_`.

A script may call a name that it builds: `menu.call("create_menu_" + name)` uses every function that starts with `create_menu_`. Short parts like `get_` are not trusted. In a project that calls `get_method_list()` or `get_script_method_list()`, a string such as `"benchmark_"` uses every function that starts with it.

```gdscript
# Bad
func _ready():
	pass

func lost():
	lost()
# Good
func _ready():
	useful()

func useful():
	pass
```

### unused-constant

Nothing reads this constant. It is often a forgotten setting: you change it and nothing happens. Use it or delete it.

```gdscript
# Bad
const SPEED := 3
# Good
const SPEED := 3
var current := SPEED
```

### unused-signal

Nothing emits this signal or connects to it. Delete it. `@warning_ignore("unused_signal")` silences this rule too.

```gdscript
# Bad
signal city_taken
# Good
signal city_taken

func _ready():
	city_taken.emit()
```

### unused-member

Nothing reads or writes this class variable. Delete it. The `bbcode` of a `RichTextEffect` is skipped: Godot reads it.

```gdscript
# Bad
var lost := 0
# Good
var turns := 0

func _process(_delta):
	turns += 1
```

### unused-class

Nothing mentions this inner class. Delete it. For the `class_name` of a whole script, see [unused-script](#unused-script).

```gdscript
# Bad
class Lost:
	pass
# Good
class Options:
	pass

var options := Options.new()
```

### unused-enum-member

Nothing mentions this enum value. Deleting it changes the numbers of the values after it, so check that no scene or save file stores them: the message says when some follow. A value placed before values in use is skipped, as it may stand for a line of a menu, and so are enums that a function takes as a parameter, and enums where every value is written, as for a file format. Enums read as a whole, with `Place.keys()`, `Place.values()` or `Place[name]`, are skipped, and so are enums used by an `@export`, since scenes store their values as plain numbers. So are values that count the others, such as `MAX` or `PLACE_COUNT`.

```gdscript
# Bad
enum Place { PORT, FOREST }
var a := Place.PORT
# Good
enum Place { PORT, FOREST }
var a := Place.PORT
var b := Place.FOREST
```

### only-used-by-tests

*Not in tests.* Only test files use this declaration, so it does nothing in the game. Move it to the tests, or delete both. A script that only tests extend is test code, and is skipped.

```gdscript
# file: test_a.gd
func _ready():
	print(LIMIT)
# Bad
const LIMIT := 3
# Good
const LIMIT := 3
var current := LIMIT
```

### incomplete-enum-match

A `match` on an enum forgets some values and has no `_:` branch. For those values nothing happens, or the function returns `null`, and Godot does not say so. This often follows the addition of a value to the enum.

A `match` that returns nothing is only reported when it handles more values than it forgets: one that handles few may not care about the others.

The rule stays silent if code follows the `match`, if it is in a loop, if gdrigor cannot tell which enum is meant, or if the matched value is not declared with that enum: an `int` may hold something else on purpose. Values that count the others, like `MAX`, or mean no value, `NULL` and `NONE`, may be missing.

```gdscript
# Bad
enum Place { PORT, FOREST }

func describe(place: Place):
	match place:
		Place.PORT:
			return "port"
# Good
enum Place { PORT, FOREST }

func describe(place: Place):
	match place:
		Place.PORT:
			return "port"
		_:
			return "elsewhere"
```

### unknown-input-action

An action given to `is_action_pressed`, `Input.get_axis` and the like is not in the `[input]` section of `project.godot`. The key does nothing, and the error only appears while playing. Built-in `ui_*` actions and those added with `InputMap.add_action` are known. If a name given to `add_action` is computed, the rule is silent for the whole project.

```gdscript
# file: project.godot
[input]
jump={
}
# Bad
func _input(event: InputEvent):
	print(event.is_action_pressed("jmup"))
# Good
func _input(event: InputEvent):
	print(event.is_action_pressed("jump"))
```

### unused-script

Nothing refers to this script: not its file name, its `class_name` or its uid, in any text file of the project: scripts, scenes, `.json`... `.md`, `.po` and `.pot` files do not count, nor do files above 128 KB. Delete it with its `.uid`.

Scripts that extend `SceneTree`, `MainLoop` or `EditorScript` are skipped, because you run them by hand. So are scripts that extend `GdUnitTestSuite` or `GutTest`, test files with a `test_...` function, the `script_templates` folder, and samples: the scripts of a folder that the `README.md` next to `project.godot` links to, as in `[samples](extra/samples)`. So are the scripts under a folder written as `"res://folder/"` in a script that uses `DirAccess`, which may load what it finds there. A computed path, like `"res://ai/%s.gd" % name`, is not seen: ignore the alert and say so in the reason.

```gdscript
# file: tool.gd
extends Node
# file: a.tscn
[ext_resource type="Script" path="res://source.gd"]
# Bad
var tool := 1
# Good
const Tool := preload("res://tool.gd")
var tool := Tool.new()
```

## Tests

These rules only look at test files, as listed in `tests`. They all need `check-function`, the name of the function that your tests call to check a result. It takes a condition, then a name: `check(condition, "name")`. Without this key they report nothing. The examples use `check-function = "check"`.

Calls through a variable also count: `var v := Checks.check`, then `v.call(...)`. A test step is a function listed in an `Array[Callable]`, or in `for step: Callable in [...]`.

Like the rules about unused code, they compare names and stay silent when in doubt.

### test-never-run

*Needs `check-function`.* Other code mentions this test function, but no chain of calls that starts from the game, from Godot or from a list of steps reaches it. It looks like a test and never runs. Add it to your list of steps, or delete it. A function that nothing mentions at all is reported by [unused-function](#unused-function).

```gdscript test
# Bad
static func island():
	other()

static func other():
	island()
# Good
static var steps: Array[Callable] = [island]

static func island():
	other()

static func other():
	pass
```

### test-without-check

*Needs `check-function`.* This step never reaches a check, directly or through the functions it calls, so it always passes. Check the result it is meant to prove.

```gdscript test
var steps: Array[Callable] = [peace]
# Bad
func peace(game):
	game.sign()
# Good
func peace(game):
	game.sign()
	Checks.check(game.at_peace(), "peace is signed")
```

### always-true-check

*Needs `check-function`.* The condition is `true`, or compares a value with itself, so the check cannot fail. Check something you can observe, or delete it. Two identical calls are fine, as in `draw(7) == draw(7)`: this tests that the result repeats.

```gdscript test
# Bad
func retreat(army):
	Checks.check(true, "the army retreats")
# Good
func retreat(army):
	Checks.check(army.units.is_empty(), "the army retreats")
```

### duplicate-check-name

*Needs `check-function`.* Two checks in the same file have the same name. When one fails, the log does not say which. Give the second a name that tells them apart.

```gdscript test
# Bad
func peace(a, b):
	Checks.check(a, "peace holds")
	Checks.check(b, "peace holds")
# Good
func peace(a, b):
	Checks.check(a, "peace holds on land")
	Checks.check(b, "peace holds at sea")
```

## Ignore comments

To keep code that a rule reports, write a comment with the name of the rule and a reason:

- `# gdrigor: ignore=size-zero (reason)` at the end of the line, or alone on the line above.
- `# gdrigor: ignore-file=size-zero (reason)` before the first function, for the whole file.

Separate several rules with commas. The two alerts below watch these comments. They cannot be disabled.

### invalid-ignore

The comment is malformed, names an unknown rule, gives no reason, or is an `ignore-file` placed after the start of the first function. It ignores nothing until you fix it.

```gdscript
# Bad
func f(items):
	var a = items.size() == 0 # gdrigor: ignore=size-zero
# Good
func f(items):
	var a = items.size() == 0 # gdrigor: ignore=size-zero (example)
```

### unused-ignore

The comment no longer hides any alert of the rule named in the message. Remove that rule from the comment, or the whole comment if it was the only one. Otherwise it would hide the next real mistake. *Fixed by `--fix`.*

```gdscript
# Bad
func f(items):
	var a = items.is_empty() # gdrigor: ignore=size-zero (example)
# Good
func f(items):
	var a = items.is_empty()
```
