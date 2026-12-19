extends SceneTree
## Headless check of the Godot binding (REQ-BIND-001): a cue plays through Godot's mixer, beat signals arrive,
## and a sound on the SFX bus ducks the Music bus. Prints PASS or FAIL and exits 0 or 1.
## With CUEWERK_DEVICE=1 the node plays straight to the OS device instead.

const KDL := """cuewerk 1
bus "Music" { compressor sidechain="SFX" threshold=-30 ratio=8 attack=1 release=50; spectrum }
bus "SFX"
sound "boom" "boom.wav" bus="SFX"
cue "loop" bpm=120 bus="Music" {
    section "a" next="a" { part "tone" "loop.wav" }
    section "b" { part "tone" "loop.wav" }
}
"""

var cw: Node
var t := 0.0
var step := 0
var beats: Array[int] = []
var sections: Array[String] = []
var scheduled := -1
var before := 0.0
var during := 0.0


func _initialize() -> void:
	var dir := OS.get_user_data_dir() + "/cuewerk_test"
	DirAccess.make_dir_recursive_absolute(dir)
	_wav(dir + "/loop.wav", 220.0, 2.0, 0.3)  # one bar at 120 BPM
	_wav(dir + "/boom.wav", 60.0, 1.0, 0.9)
	var f := FileAccess.open(dir + "/test.kdl", FileAccess.WRITE)
	f.store_string(KDL)
	f.close()
	cw = ClassDB.instantiate("Cuewerk")
	if cw == null:
		_finish(false, "the Cuewerk class is not registered: is the extension built?")
		return
	cw.device = OS.get_environment("CUEWERK_DEVICE") == "1"
	root.add_child(cw)
	cw.beat.connect(func(_p: int, b: int, _time: float) -> void: beats.append(b))
	cw.section.connect(func(_p: int, s: String, _time: float) -> void: sections.append(s))
	cw.scheduled.connect(func(_p: int, _s: String, bar: int) -> void: scheduled = bar)


func _process(delta: float) -> bool:
	t += delta
	if step == 0 and t > 0.2:
		step = 1
		var err: String = cw.load_project(OS.get_user_data_dir() + "/cuewerk_test/test.kdl")
		if err != "":
			return _finish(false, "load_project: " + err)
		var id: int = cw.play("loop")
		cw.go_after(id, "b", 2, "")
	elif step == 1 and t > 2.5:
		step = 2
		before = _level()
		cw.play_sound("boom")
	elif step == 2 and t > 2.8:
		step = 3
		during = _level()
	elif step == 3 and t > 6.0:
		var ok := beats.size() >= 8 and beats[0] == 0 and beats[3] == 3
		ok = ok and during < before * 0.5 and before > 0.05
		ok = ok and scheduled == 2 and sections.has("b")
		return _finish(ok, "beats %s, Music level %.3f then %.3f while the boom sounds, scheduled bar %d, sections %s" % [beats, before, during, scheduled, sections])
	return false


func _level() -> float:
	var bands: PackedFloat32Array = cw.spectrum("Music", 8, 100.0, 1000.0)
	var m := 0.0
	for b in bands:
		m = maxf(m, b)
	return m


func _finish(ok: bool, msg: String) -> bool:
	print(("PASS " if ok else "FAIL ") + msg)
	quit(0 if ok else 1)
	return true


func _wav(path: String, hz: float, secs: float, amp: float) -> void:
	var rate := 48000
	var n := int(rate * secs)
	var data := PackedByteArray()
	data.resize(n * 4)
	for i in n:
		var v := int(amp * 32767.0 * sin(TAU * hz * i / rate))
		data.encode_s16(i * 4, v)
		data.encode_s16(i * 4 + 2, v)
	var w := AudioStreamWAV.new()
	w.format = AudioStreamWAV.FORMAT_16_BITS
	w.stereo = true
	w.mix_rate = rate
	w.data = data
	w.save_to_wav(path)
