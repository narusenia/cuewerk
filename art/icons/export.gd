extends SceneTree
## Exports the editor icons from art/icons (the sources, 512 x 512 SVG) for both engines:
## Godot gets the SVGs under its class names in godot/demo/icons; Unity gets 64 px PNGs under its component names in
## unity/Editor/Icons. Run from the repository root: `mise run icons`.

# source name -> [Godot class or "", Unity component or ""]
const NAMES := {
	"Cuewerk": ["Cuewerk", "CuewerkAudio"],
	"CuewerkCue": ["CuewerkCue", "CuewerkCue"],
	"CuewerkSpeaker": ["CuewerkSpeaker3D", "CuewerkSpeaker"],
	"CuewerkListener": ["CuewerkListener3D", "CuewerkListener"],
	"CuewerkZone": ["CuewerkZone3D", "CuewerkZone"],
	"CuewerkPlayer": ["CuewerkPlayer", ""],
}


func _initialize() -> void:
	var root := OS.get_environment("PWD")
	var ok := true
	for src in NAMES:
		var svg := FileAccess.get_file_as_string(root + "/art/icons/" + src + ".svg")
		if svg == "":
			push_error("missing art/icons/%s.svg" % src)
			ok = false
			continue
		var godot: String = NAMES[src][0]
		var unity: String = NAMES[src][1]
		if godot != "":
			var f := FileAccess.open(root + "/godot/demo/icons/" + godot + ".svg", FileAccess.WRITE)
			f.store_string(svg)
			f.close()
		if unity != "":
			var img := Image.new()
			img.load_svg_from_string(svg, 64.0 / 512.0)
			img.save_png(root + "/unity/Editor/Icons/" + unity + ".png")
	quit(0 if ok else 1)
