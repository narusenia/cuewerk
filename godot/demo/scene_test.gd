extends SceneTree
## Headless check of the scene nodes: a CuewerkCue plays from the project setting through an automatic Cuewerk
## node, `await player.wait_bar()` resolves on its bar, a CuewerkZone3D switches a state when the listener is
## inside it (and again after the cue restarts, with no stray `ended`), and a looping CuewerkSpeaker3D fades with
## distance and reports when stopped. Prints PASS or FAIL.

const KDL := """cuewerk 1
bus "SFX" { spectrum }
sound "hum" "hum.wav" bus="SFX" loop=#true near=1 far=20
cue "loop" bpm=120 {
    section "a" next="a" { part "tone" "loop.wav" }
    section "b" next="a" { part "tone" "loop.wav" }
    state "to_b" section="b" at="bar"
}
"""

var cue: Node
var speaker: Node3D
var t := 0.0
var step := 0
var beats := 0
var scheduled := ""
var waited := -1.0
var near := 0.0
var far := 0.0
var finished := false
var picker := ""
var ended := 0
var again := ""


func _initialize() -> void:
	var dir := OS.get_user_data_dir() + "/cuewerk_scene_test"
	DirAccess.make_dir_recursive_absolute(dir)
	_wav(dir + "/loop.wav", 330.0, 2.0, 0.3)
	_wav(dir + "/hum.wav", 220.0, 0.5, 0.5)
	var f := FileAccess.open(dir + "/test.kdl", FileAccess.WRITE)
	f.store_string(KDL)
	f.close()
	ProjectSettings.set_setting("cuewerk/project", dir + "/test.kdl")
	if not ClassDB.class_exists("CuewerkCue"):
		_finish(false, "the scene classes are not registered: is the extension built?")
		return
	var listener: Node3D = ClassDB.instantiate("CuewerkListener3D")
	root.add_child(listener)
	cue = ClassDB.instantiate("CuewerkCue")
	cue.cue = "loop"
	cue.beat.connect(func(_b: int, _time: float) -> void: beats += 1)
	cue.scheduled.connect(func(s: String, _bar: int) -> void: scheduled = s)
	cue.ended.connect(func() -> void: ended += 1)
	root.add_child(cue)
	var zone: Node3D = ClassDB.instantiate("CuewerkZone3D")
	zone.enter_state = "to_b"
	root.add_child(zone)
	zone.target = zone.get_path_to(cue)
	speaker = ClassDB.instantiate("CuewerkSpeaker3D")
	speaker.sound = "hum"
	speaker.autoplay = true
	speaker.position = Vector3(5, 0, 0)
	speaker.finished.connect(func() -> void: finished = true)
	root.add_child(speaker)
	# The editor's pickers: the name properties list the project's names.
	for p in speaker.get_property_list():
		if p.name == "sound":
			picker = p.hint_string
	for p in cue.get_property_list():
		if p.name == "start_state":
			picker += "|" + p.hint_string


func _wait_for_bar() -> void:
	var player = cue.get_player()
	if player == null:
		return
	await player.wait_bar(2)
	waited = player.song_time()


func _process(delta: float) -> bool:
	t += delta
	if step == 0 and t > 0.2:
		step = 1
		_wait_for_bar()  # nodes are ready from the first frame
	elif step == 1 and t > 1.0:
		step = 2
		near = _level()
		speaker.position = Vector3(50, 0, 0)  # beyond far: silent
	elif step == 2 and t > 1.5:
		step = 3
		far = _level()
		speaker.stop()
	elif step == 3 and t > 5.0:
		step = 4
		again = scheduled
		scheduled = ""
		cue.play()  # a restart: the zone sends its state to the new player
	elif step == 4 and t > 6.0:
		var ok := cue.get_player() != null and beats >= 6 and again == "b" and scheduled == "b" and ended == 0
		ok = ok and absf(waited - 4.0) < 0.15
		ok = ok and near > 0.05 and far < 0.001 and finished and picker == "hum|to_b"
		return _finish(ok, "beats %d, scheduled %s then %s after a restart, ended %d, waited until song time %.3f, speaker level %.3f near then %.4f far, finished %s, pickers %s" % [beats, again, scheduled, ended, waited, near, far, finished, picker])
	return false


func _level() -> float:
	var bands: PackedFloat32Array = Engine.get_main_loop().root.get_node("Cuewerk").spectrum("SFX", 8, 100.0, 1000.0)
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
