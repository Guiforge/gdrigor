class_name Report
extends RefCounted
## A class written the way the typing rules ask, with its save format.

enum Outcome {
	VICTORY,
	DEFEAT,
	TRUCE,
}


class Duel:
	extends RefCounted

	var rounds: int
	var outcome: Outcome


	func _init(r: int, o: Outcome) -> void:
		rounds = r
		outcome = o


	func to_data() -> Dictionary:
		return { "rounds": rounds, "outcome": outcome }


	static func from_data(d: Dictionary) -> Duel:
		var saved: int = d["outcome"]
		return Duel.new(d["rounds"], saved as Outcome)


var title: String
var loot: Dictionary[String, int] = { }
var lines: Array[String] = []
var leader: Duel
var rematch: Duel
var duels: Array[Duel] = []


func to_data() -> Dictionary[String, Variant]:
	return {
		"title": title,
		"loot": loot.duplicate(),
		"lines": self.lines,
		"leader": leader.to_data(),
		"rematch": { } if rematch == null else rematch.to_data(),
		"duels": duels.map(
			func(d: Duel) -> Dictionary:
				return d.to_data(),
		),
	}


static func from_data(d: Dictionary[String, Variant]) -> Report:
	var r := Report.new()
	r.title = d["title"]
	r.loot.assign(d["loot"])
	r.lines.assign(d["lines"])
	r.leader = Duel.from_data(d["leader"])
	var saved: Dictionary = d["rematch"]
	if not saved.is_empty():
		r.rematch = Duel.from_data(saved)
	for duel: Dictionary in d["duels"]:
		r.duels.append(Duel.from_data(duel))
	return r


func gain(item: String, count: int) -> void:
	loot[item] = loot.get(item, 0) + count


func reset() -> void:
	self.loot = { "gold": 3, "wood": 2 }
	loot.merge({ "gold": 3, "wood": 2 })
