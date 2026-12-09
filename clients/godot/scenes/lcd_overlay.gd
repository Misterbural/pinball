extends Control
class_name LcdOverlay

## Backbox LCD & Telemetry HUD Overlay for Godot 4 (RD-7, RD-8, UX-5, PI-1).

var table_title: String = "PINBALL 10KHZ"
var status_message: String = ""
var last_snap: Dictionary = {}

var panel: PanelContainer
var title_label: Label
var phase_label: Label
var ball_label: Label
var score_label: Label
var players_label: Label
var banner_label: Label
var modes_label: Label
var telemetry_label: Label
var status_label: Label


func _ready() -> void:
	_build_ui()


func set_status_message(msg: String) -> void:
	status_message = msg
	if status_label != null:
		status_label.text = msg
		status_label.visible = not msg.is_empty()


func update_from_snapshot(snap: Dictionary, table_name: String) -> void:
	last_snap = snap
	table_title = table_name
	if title_label == null:
		return

	title_label.text = table_name.to_upper()

	var lcd: Dictionary = snap.get("lcd", {})
	var cab: Dictionary = snap.get("cabinet", {})
	var game_state := str(lcd.get("game_state", "Attract"))
	var curr_player := int(lcd.get("current_player", 1))
	var num_players := maxi(1, int(lcd.get("num_players", 1)))
	var curr_ball := int(lcd.get("current_ball", 1))
	var balls_per_game := int(lcd.get("balls_per_game", 3))
	var scores: Array = lcd.get("scores", [0])

	phase_label.text = game_state.to_upper()
	ball_label.text = "BALL %d / %d" % [curr_ball, balls_per_game]

	var active_score: int = 0
	if curr_player - 1 >= 0 and curr_player - 1 < scores.size():
		active_score = int(scores[curr_player - 1])
	score_label.text = _format_score(active_score)

	var p_parts: PackedStringArray = []
	for i in range(num_players):
		var sc: int = int(scores[i]) if i < scores.size() else 0
		var marker := ">" if (i + 1 == curr_player) else " "
		p_parts.append("%sP%d: %s" % [marker, i + 1, _format_score(sc)])
	players_label.text = "   ".join(p_parts)

	if bool(cab.get("tilted", false)):
		banner_label.text = "T I L T — FLIPPERS LOCKED"
		banner_label.modulate = Color(1.0, 0.3, 0.3)
	elif int(cab.get("tilt_warnings", 0)) > 0:
		banner_label.text = "TILT WARNING x%d" % int(cab.get("tilt_warnings", 0))
		banner_label.modulate = Color(1.0, 0.78, 0.2)
	elif lcd.has("video_mode") and typeof(lcd["video_mode"]) == TYPE_DICTIONARY and bool(lcd["video_mode"].get("active", false)):
		var vm: Dictionary = lcd["video_mode"]
		banner_label.text = "VIDEO MODE: %s (%.1fs | SCORE %d)" % [
			str(vm.get("title", "ACTIVE")),
			float(vm.get("time_remaining_s", 0.0)),
			int(vm.get("score", 0))
		]
		banner_label.modulate = Color(0.3, 0.92, 1.0)
	else:
		var bt := str(lcd.get("banner_title", ""))
		var bs := str(lcd.get("banner_subtitle", ""))
		var save_s := float(lcd.get("ball_save_remaining_s", 0.0))
		if not bt.is_empty():
			banner_label.text = bt if bs.is_empty() else "%s — %s" % [bt, bs]
			banner_label.modulate = Color(0.95, 0.95, 1.0)
		elif save_s > 0.0:
			banner_label.text = "BALL SAVE: %.1fs" % save_s
			banner_label.modulate = Color(0.25, 0.95, 0.65)
		else:
			banner_label.text = "1: Start   Enter: Plunge   Shift/Z/Slash: Flippers   A/D/W: Nudge   F3: Debug   C: Cam"
			banner_label.modulate = Color(0.68, 0.75, 0.85)

	var active_modes: Array = lcd.get("active_modes", [])
	var mode_lines: PackedStringArray = []
	for m in active_modes:
		mode_lines.append("MODE: %s" % str(m).to_upper())
	for t in lcd.get("mode_timers", []):
		mode_lines.append("TIMER %s: %.1fs" % [str(t.get("timer_id", "")), float(t.get("remaining_s", 0.0))])
	for c in lcd.get("counters", []):
		mode_lines.append("%s: %d / %d" % [str(c.get("id", "")).to_upper(), int(c.get("value", 0)), int(c.get("max", 0))])
	modes_label.text = "\n".join(mode_lines)

	var tick := int(snap.get("tick", 0))
	var balls: Array = snap.get("balls", [])
	var speed := 0.0
	if balls.size() > 0:
		var vel = balls[0].get("vel", [0, 0, 0])
		if typeof(vel) == TYPE_ARRAY and vel.size() >= 3:
			speed = Vector3(float(vel[0]), float(vel[1]), float(vel[2])).length()
		elif typeof(vel) == TYPE_DICTIONARY:
			speed = Vector3(float(vel.get("x", 0)), float(vel.get("y", 0)), float(vel.get("z", 0))).length()
	telemetry_label.text = "FPS %d | TICK %d | BALL0 %.2f m/s" % [Engine.get_frames_per_second(), tick, speed]


func _format_score(value: int) -> String:
	var s := str(value)
	var out := ""
	var count := 0
	for i in range(s.length() - 1, -1, -1):
		if count > 0 and count % 3 == 0:
			out = "," + out
		out = s[i] + out
		count += 1
	return out


func _build_ui() -> void:
	panel = PanelContainer.new()
	panel.position = Vector2(18, 18)
	panel.custom_minimum_size = Vector2(460, 150)
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0.04, 0.06, 0.09, 0.86)
	sb.border_color = Color(0.18, 0.72, 0.85, 0.75)
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(8)
	sb.set_content_margin_all(12)
	panel.add_theme_stylebox_override("panel", sb)
	add_child(panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 6)
	panel.add_child(vbox)

	var top_row := HBoxContainer.new()
	top_row.add_theme_constant_override("separation", 14)
	vbox.add_child(top_row)

	title_label = Label.new()
	title_label.text = table_title
	title_label.add_theme_color_override("font_color", Color(0.88, 0.94, 1.0))
	top_row.add_child(title_label)

	phase_label = Label.new()
	phase_label.text = "ATTRACT"
	phase_label.add_theme_color_override("font_color", Color(0.22, 0.86, 0.96))
	top_row.add_child(phase_label)

	ball_label = Label.new()
	ball_label.text = "BALL 1 / 3"
	ball_label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	ball_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
	top_row.add_child(ball_label)

	score_label = Label.new()
	score_label.text = "0"
	score_label.add_theme_font_size_override("font_size", 34)
	score_label.add_theme_color_override("font_color", Color(0.22, 0.88, 0.96))
	vbox.add_child(score_label)

	players_label = Label.new()
	players_label.text = ">P1: 0"
	players_label.add_theme_color_override("font_color", Color(0.75, 0.82, 0.92))
	vbox.add_child(players_label)

	banner_label = Label.new()
	banner_label.text = "1: Start   Enter: Plunge   Shift/Z/Slash: Flippers   F3: Debug   C: Cam"
	banner_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	vbox.add_child(banner_label)

	modes_label = Label.new()
	modes_label.text = ""
	modes_label.add_theme_color_override("font_color", Color(0.98, 0.74, 0.25))
	vbox.add_child(modes_label)

	telemetry_label = Label.new()
	telemetry_label.text = "FPS 0 | TICK 0"
	telemetry_label.add_theme_color_override("font_color", Color(0.55, 0.65, 0.78))
	vbox.add_child(telemetry_label)

	status_label = Label.new()
	status_label.position = Vector2(18, 220)
	status_label.add_theme_color_override("font_color", Color(1.0, 0.78, 0.3))
	status_label.visible = not status_message.is_empty()
	status_label.text = status_message
	add_child(status_label)
