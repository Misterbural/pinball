extends Node3D
class_name PlayfieldController

## Data-driven Godot 4 Playfield Renderer & FFI Host (AR-1, AR-3, HP-2, PI-1).
## Dynamically constructs 3D colliders, mechanisms, lamps, and balls purely from TablePackage JSON.

@export var default_table_rel_path: String = "../../tables/showcase-reef"
@export var use_3thread_runtime: bool = true
@export var sim_seed: int = 42

const BALL_RADIUS_DEFAULT: float = 0.0135

var table_width: float = 0.51435
var table_length: float = 1.0668
var table_pkg: Dictionary = {}

var sim_node: Node = null
var sim_available: bool = false
var paused: bool = false
var slow_mo_scale: float = 1.0
var plunger_held: bool = false
var plunger_pull: float = 0.0
var camera_preset_idx: int = 0

var static_root: Node3D
var balls_root: Node3D
var mechs_root: Node3D
var lamps_root: Node3D

var ball_nodes: Dictionary = {}        # int id -> MeshInstance3D
var flipper_pivots: Dictionary = {}    # String id -> Node3D
var mech_nodes: Dictionary = {}        # String id -> Dictionary metadata + Node3D
var lamp_nodes: Dictionary = {}        # String id -> Dictionary { mesh, mat, light, base_color, kind }

var ball_material: StandardMaterial3D
var ball_mesh: SphereMesh
var last_snapshot: Dictionary = {}

@onready var cabinet_root: Node3D = get_parent() as Node3D
@onready var debug_overlay: Node3D = get_parent().get_node_or_null("DebugOverlay")
@onready var lcd_overlay: Control = get_node_or_null("/root/Main/HudLayer/LcdOverlay")
@onready var camera: Camera3D = get_node_or_null("/root/Main/Camera3D")


func _ready() -> void:
	static_root = Node3D.new()
	static_root.name = "StaticGeometry"
	add_child(static_root)

	mechs_root = Node3D.new()
	mechs_root.name = "Mechanisms"
	add_child(mechs_root)

	lamps_root = Node3D.new()
	lamps_root.name = "Lamps"
	add_child(lamps_root)

	balls_root = Node3D.new()
	balls_root.name = "Balls"
	add_child(balls_root)

	ball_mesh = SphereMesh.new()
	ball_mesh.radius = BALL_RADIUS_DEFAULT
	ball_mesh.height = BALL_RADIUS_DEFAULT * 2.0
	ball_mesh.radial_segments = 24
	ball_mesh.rings = 16

	ball_material = StandardMaterial3D.new()
	ball_material.albedo_color = Color(0.86, 0.9, 0.95)
	ball_material.metallic = 0.96
	ball_material.roughness = 0.08
	ball_material.clearcoat_enabled = true

	_init_ffi_bridge()
	_load_table_from_path(_resolve_table_dir(default_table_rel_path))
	_apply_camera_preset(0)


func _exit_tree() -> void:
	if sim_available and sim_node != null:
		if sim_node.has_method("runtime_stop_10khz") and sim_node.call("is_runtime_active"):
			sim_node.call("runtime_stop_10khz")
		if sim_node.has_method("destroy_sim"):
			sim_node.call("destroy_sim")


func _init_ffi_bridge() -> void:
	if ClassDB.class_exists(&"PinballSimNode"):
		sim_node = ClassDB.instantiate(&"PinballSimNode")
		if sim_node != null:
			sim_node.name = "PinballSimNode"
			add_child(sim_node)
			sim_node.call("create_sim", sim_seed)
			if sim_node.has_signal("dof_event"):
				sim_node.connect("dof_event", Callable(self, "_on_dof_event"))
			sim_available = true
			return

	sim_available = false
	if lcd_overlay != null and lcd_overlay.has_method("set_status_message"):
		lcd_overlay.call(
			"set_status_message",
			"3D PREVIEW MODE (GDExtension not compiled yet — build pinball_ffi + gdextension/CMakeLists.txt)"
		)


func _resolve_table_dir(rel_path: String) -> String:
	var project_dir := ProjectSettings.globalize_path("res://")
	return project_dir.path_join(rel_path).simplify_path()


func _load_table_from_path(dir_path: String) -> void:
	var bundle_file := dir_path.path_join("bundle.json")
	if not FileAccess.file_exists(bundle_file):
		push_warning("Bundle not found at %s" % bundle_file)
		return

	var json_text := FileAccess.get_file_as_string(bundle_file)
	var parsed = JSON.parse_string(json_text)
	if typeof(parsed) != TYPE_DICTIONARY:
		push_warning("Invalid TablePackage JSON in %s" % bundle_file)
		return

	table_pkg = parsed
	_rebuild_table_geometry(table_pkg)

	if sim_available and sim_node != null:
		var rc: int = sim_node.call("load_table_dir", dir_path)
		if rc < 0:
			rc = sim_node.call("load_table_json", json_text)
		if rc < 0:
			push_error("FFI table load failed: %s" % str(sim_node.call("last_error")))
			return

		sim_node.call("start_game", 1, false)
		if use_3thread_runtime:
			var rt_rc: int = sim_node.call("runtime_start_10khz")
			if rt_rc < 0:
				push_warning("runtime_start_10khz failed (%d): %s" % [rt_rc, str(sim_node.call("last_error"))])
		_refresh_lcd_from_snapshot(last_snapshot)


func _process(delta: float) -> void:
	if plunger_held and sim_available:
		plunger_pull = minf(1.0, plunger_pull + delta * 1.15)
		_send_input({"PlungerPull": plunger_pull})

	if not sim_available or sim_node == null:
		return

	var snap_json: String = ""
	if use_3thread_runtime and sim_node.call("is_runtime_active"):
		snap_json = str(sim_node.call("runtime_latest_snapshot_json"))
		var _audio_json: String = str(sim_node.call("runtime_drain_audio_json"))
	else:
		if not paused:
			var dt_us: int = int(clampf(delta, 0.0, 0.033) * 1_000_000.0 * slow_mo_scale)
			if dt_us >= 100:
				sim_node.call("step_us", dt_us)
		snap_json = str(sim_node.call("get_snapshot_json", 0.5))

	sim_node.call("poll_dof_events")

	if not snap_json.is_empty():
		var snap = JSON.parse_string(snap_json)
		if typeof(snap) == TYPE_DICTIONARY:
			last_snapshot = snap
			_apply_snapshot(snap)


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and not event.echo:
		var key_ev := event as InputEventKey
		if key_ev.keycode == KEY_SHIFT:
			if key_ev.location == KEY_LOCATION_LEFT:
				_send_input({"LeftFlipper": key_ev.pressed})
				get_viewport().set_input_as_handled()
				return
			elif key_ev.location == KEY_LOCATION_RIGHT:
				_send_input({"RightFlipper": key_ev.pressed})
				get_viewport().set_input_as_handled()
				return

	if event.is_action_pressed("flip_left"):
		_send_input({"LeftFlipper": true})
	elif event.is_action_released("flip_left"):
		_send_input({"LeftFlipper": false})
	elif event.is_action_pressed("flip_right"):
		_send_input({"RightFlipper": true})
	elif event.is_action_released("flip_right"):
		_send_input({"RightFlipper": false})
	elif event.is_action_pressed("action_btn"):
		_send_input({"ActionButton": true})
	elif event.is_action_released("action_btn"):
		_send_input({"ActionButton": false})
	elif event.is_action_pressed("plunger"):
		plunger_held = true
	elif event.is_action_released("plunger"):
		plunger_held = false
		plunger_pull = 0.0
		_send_input("PlungerRelease")
	elif event.is_action_pressed("nudge_left"):
		_send_input({"Nudge": {"fx": -1.25, "fy": 0.25}})
	elif event.is_action_pressed("nudge_right"):
		_send_input({"Nudge": {"fx": 1.25, "fy": 0.25}})
	elif event.is_action_pressed("nudge_fwd"):
		_send_input({"Nudge": {"fx": 0.0, "fy": 1.35}})
	elif event.is_action_pressed("start_game"):
		if sim_available:
			sim_node.call("start_game", 1, false)
			_send_input("Start")
	elif event.is_action_pressed("extra_ball"):
		_send_input("ExtraBall")
	elif event.is_action_pressed("service_key"):
		_send_input("ServiceKey")
	elif event.is_action_pressed("toggle_pause"):
		paused = not paused
		if sim_available:
			sim_node.call("command_json", JSON.stringify({"type": "SetPaused", "paused": paused}))
	elif event.is_action_pressed("toggle_debug"):
		if debug_overlay != null and debug_overlay.has_method("toggle_enabled"):
			debug_overlay.call("toggle_enabled")
	elif event.is_action_pressed("camera_cycle"):
		camera_preset_idx = (camera_preset_idx + 1) % 3
		_apply_camera_preset(camera_preset_idx)


func _send_input(payload) -> void:
	if not sim_available or sim_node == null:
		return
	var json_str := JSON.stringify(payload)
	if use_3thread_runtime and sim_node.call("is_runtime_active"):
		sim_node.call("runtime_push_input_json", json_str)
	else:
		sim_node.call("push_input_json", json_str)


func _on_dof_event(_kind: int, _number: int, _state: int, _intensity: float, _duration_ms: int, _id: String) -> void:
	# Hook point for real-cabinet DOF hardware bridges or Godot controller haptics.
	pass


func _apply_camera_preset(preset: int) -> void:
	if camera == null:
		return
	match preset:
		0: # Standing player view
			camera.position = Vector3(0.0, 0.92, 0.96)
			camera.look_at(Vector3(0.0, 0.02, 0.06), Vector3.UP)
			camera.fov = 46.0
		1: # Low / flipper-focus view
			camera.position = Vector3(0.0, 0.48, 0.84)
			camera.look_at(Vector3(0.0, 0.02, 0.16), Vector3.UP)
			camera.fov = 42.0
		2: # Top-down calibration view
			camera.position = Vector3(0.0, 1.38, 0.02)
			camera.look_at(Vector3(0.0, 0.0, 0.0), Vector3(0, 0, -1))
			camera.fov = 44.0


# ---------------------------------------------------------------------------
# Canonical Coordinate Helpers (docs/ARCHITECTURE.md)
# ---------------------------------------------------------------------------

func _read_vec3(v) -> Vector3:
	if typeof(v) == TYPE_ARRAY and v.size() >= 3:
		return Vector3(float(v[0]), float(v[1]), float(v[2]))
	if typeof(v) == TYPE_DICTIONARY:
		return Vector3(float(v.get("x", 0.0)), float(v.get("y", 0.0)), float(v.get("z", 0.0)))
	return Vector3.ZERO


func _read_quat(q) -> Quaternion:
	if typeof(q) == TYPE_ARRAY and q.size() >= 4:
		return Quaternion(float(q[0]), float(q[1]), float(q[2]), float(q[3]))
	if typeof(q) == TYPE_DICTIONARY:
		return Quaternion(
			float(q.get("x", 0.0)),
			float(q.get("y", 0.0)),
			float(q.get("z", 0.0)),
			float(q.get("w", 1.0))
		)
	return Quaternion.IDENTITY


func pf_to_3d(pf: Vector3) -> Vector3:
	return Vector3(pf.x - 0.5 * table_width, pf.z, 0.5 * table_length - pf.y)


func pf_vec_to_3d(pf: Vector3) -> Vector3:
	return Vector3(pf.x, pf.z, -pf.y)


func pf_quat_to_3d(pf_q: Quaternion) -> Quaternion:
	return Quaternion(pf_q.x, pf_q.z, -pf_q.y, pf_q.w).normalized()


func _color_from_hint(hint, fallback: Color) -> Color:
	if typeof(hint) == TYPE_ARRAY and hint.size() >= 3:
		var a: float = float(hint[3]) if hint.size() >= 4 else 1.0
		return Color(float(hint[0]), float(hint[1]), float(hint[2]), a)
	return fallback


# ---------------------------------------------------------------------------
# Data-Driven Table Mesh Construction
# ---------------------------------------------------------------------------

func _clear_children(node: Node) -> void:
	for c in node.get_children():
		node.remove_child(c)
		c.queue_free()


func _rebuild_table_geometry(pkg: Dictionary) -> void:
	_clear_children(static_root)
	_clear_children(mechs_root)
	_clear_children(lamps_root)
	_clear_children(balls_root)
	ball_nodes.clear()
	flipper_pivots.clear()
	mech_nodes.clear()
	lamp_nodes.clear()

	var dims: Dictionary = pkg.get("dimensions", {})
	table_width = float(dims.get("width", 0.51435))
	table_length = float(dims.get("length", 1.0668))
	var playfield_z := float(dims.get("playfield_z", 0.0))

	if debug_overlay != null and debug_overlay.has_method("set_dimensions"):
		debug_overlay.call("set_dimensions", table_width, table_length)

	# Playfield wood slab
	var pf_mesh := BoxMesh.new()
	pf_mesh.size = Vector3(table_width, 0.022, table_length)
	var pf_mat := StandardMaterial3D.new()
	var is_showcase := bool(pkg.get("meta", {}).get("is_showcase", false))
	pf_mat.albedo_color = Color(0.07, 0.24, 0.34) if is_showcase else Color(0.14, 0.17, 0.22)
	pf_mat.roughness = 0.22
	pf_mat.clearcoat_enabled = true
	var pf_inst := MeshInstance3D.new()
	pf_inst.mesh = pf_mesh
	pf_inst.material_override = pf_mat
	pf_inst.position = Vector3(0.0, playfield_z - 0.011, 0.0)
	static_root.add_child(pf_inst)

	# Static Colliders
	for col in pkg.get("colliders", []):
		if not bool(col.get("visible", true)) or bool(col.get("is_sensor", false)):
			continue
		var role := str(col.get("role", "Wall"))
		if role == "Playfield" or role == "Glass":
			continue
		_build_collider_visual(col)

	# Mechanisms
	for mech in pkg.get("mechanisms", []):
		_build_mechanism_visual(mech)

	# Lamps
	var wiring: Dictionary = pkg.get("wiring", {})
	for lamp in wiring.get("lamps", []):
		_build_lamp_visual(lamp)


func _build_collider_visual(col: Dictionary) -> void:
	var shape: Dictionary = col.get("shape", {})
	var stype := str(shape.get("type", ""))
	var role := str(col.get("role", "Wall"))
	var fallback_col := Color(0.45, 0.52, 0.62)
	if role == "Rubber" or role == "Post":
		fallback_col = Color(0.85, 0.3, 0.25)
	elif role == "Wireform" or role == "Rail":
		fallback_col = Color(0.78, 0.82, 0.88)
	elif role == "Ramp":
		fallback_col = Color(0.25, 0.72, 0.88, 0.55)
	var col_color := _color_from_hint(col.get("color_hint", null), fallback_col)

	var mat := StandardMaterial3D.new()
	mat.albedo_color = col_color
	mat.roughness = 0.2 if (role == "Wireform" or role == "Rail") else 0.45
	mat.metallic = 0.85 if (role == "Wireform" or role == "Rail") else 0.1
	if col_color.a < 0.98:
		mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA

	match stype:
		"Box":
			var center := _read_vec3(shape.get("center", [0, 0, 0]))
			var he := _read_vec3(shape.get("half_extents", [0.01, 0.01, 0.01]))
			var rot := _read_quat(shape.get("rotation", [0, 0, 0, 1]))
			var bm := BoxMesh.new()
			bm.size = Vector3(maxf(0.002, he.x * 2.0), maxf(0.002, he.z * 2.0), maxf(0.002, he.y * 2.0))
			var inst := MeshInstance3D.new()
			inst.mesh = bm
			inst.material_override = mat
			inst.position = pf_to_3d(center)
			inst.quaternion = pf_quat_to_3d(rot)
			static_root.add_child(inst)
		"Cylinder":
			var base := _read_vec3(shape.get("base", [0, 0, 0]))
			var h := float(shape.get("height", 0.03))
			var r := float(shape.get("radius", 0.01))
			var cm := CylinderMesh.new()
			cm.top_radius = r
			cm.bottom_radius = r
			cm.height = maxf(0.002, h)
			var inst := MeshInstance3D.new()
			inst.mesh = cm
			inst.material_override = mat
			inst.position = pf_to_3d(base + Vector3(0, 0, h * 0.5))
			static_root.add_child(inst)
		"Capsule":
			var a := _read_vec3(shape.get("a", [0, 0, 0]))
			var b := _read_vec3(shape.get("b", [0, 0, 0]))
			var r := float(shape.get("radius", 0.006))
			_add_segment_mesh(static_root, a, b, r, mat)
		"WireformRail":
			var wire_r := float(shape.get("wire_radius", 0.003))
			_add_polyline_mesh(static_root, shape.get("path_a", []), wire_r, mat)
			_add_polyline_mesh(static_root, shape.get("path_b", []), wire_r, mat)
		"TriangleMesh":
			var verts: Array = shape.get("vertices", [])
			var indices: Array = shape.get("indices", [])
			if verts.size() >= 3 and indices.size() >= 1:
				var st := SurfaceTool.new()
				st.begin(Mesh.PRIMITIVE_TRIANGLES)
				for tri in indices:
					if typeof(tri) == TYPE_ARRAY and tri.size() >= 3:
						for idx_i in [int(tri[0]), int(tri[1]), int(tri[2])]:
							if idx_i >= 0 and idx_i < verts.size():
								st.add_vertex(pf_to_3d(_read_vec3(verts[idx_i])))
				st.generate_normals()
				var inst := MeshInstance3D.new()
				inst.mesh = st.commit()
				inst.material_override = mat
				static_root.add_child(inst)


func _add_polyline_mesh(parent: Node3D, pts: Array, radius: float, mat: Material) -> void:
	for i in range(pts.size() - 1):
		_add_segment_mesh(parent, _read_vec3(pts[i]), _read_vec3(pts[i + 1]), radius, mat)


func _add_segment_mesh(parent: Node3D, a_pf: Vector3, b_pf: Vector3, radius: float, mat: Material) -> void:
	var a := pf_to_3d(a_pf)
	var b := pf_to_3d(b_pf)
	var diff := b - a
	var length := diff.length()
	if length < 0.0005:
		return
	var cyl := CylinderMesh.new()
	cyl.top_radius = radius
	cyl.bottom_radius = radius
	cyl.height = length
	var inst := MeshInstance3D.new()
	inst.mesh = cyl
	inst.material_override = mat
	inst.position = (a + b) * 0.5
	var up := diff.normalized()
	if absf(up.dot(Vector3.UP)) > 0.999:
		inst.rotation = Vector3.ZERO if up.y > 0.0 else Vector3(PI, 0.0, 0.0)
	else:
		inst.basis = Basis(Quaternion(Vector3.UP, up))
	parent.add_child(inst)


func _build_mechanism_visual(mech: Dictionary) -> void:
	var mtype := str(mech.get("type", ""))
	var mid := str(mech.get("id", ""))

	match mtype:
		"Flipper":
			var pivot := _read_vec3(mech.get("pivot", [0, 0, 0]))
			var length := float(mech.get("length", 0.057))
			var base_r := float(mech.get("base_radius", 0.011))
			var tip_r := float(mech.get("tip_radius", 0.006))
			var height := float(mech.get("height", 0.025))
			var rest_angle := float(mech.get("rest_angle_rad", 0.0))
			var col := _color_from_hint(mech.get("color_hint", null), Color(0.15, 0.85, 0.88))

			var piv_node := Node3D.new()
			piv_node.name = mid
			piv_node.position = pf_to_3d(pivot + Vector3(0, 0, height * 0.5))
			piv_node.rotation.y = rest_angle
			mechs_root.add_child(piv_node)

			var mat := StandardMaterial3D.new()
			mat.albedo_color = col
			mat.roughness = 0.35

			var body := BoxMesh.new()
			body.size = Vector3(length, height, (base_r + tip_r))
			var body_inst := MeshInstance3D.new()
			body_inst.mesh = body
			body_inst.material_override = mat
			body_inst.position = Vector3(length * 0.5, 0.0, 0.0)
			piv_node.add_child(body_inst)

			var hub := CylinderMesh.new()
			hub.top_radius = base_r
			hub.bottom_radius = base_r
			hub.height = height
			var hub_inst := MeshInstance3D.new()
			hub_inst.mesh = hub
			hub_inst.material_override = mat
			piv_node.add_child(hub_inst)

			flipper_pivots[mid] = piv_node

		"PopBumper":
			var center := _read_vec3(mech.get("center", [0, 0, 0]))
			var r := float(mech.get("radius", 0.022))
			var h := float(mech.get("height", 0.032))
			var cyl := CylinderMesh.new()
			cyl.top_radius = r * 1.15
			cyl.bottom_radius = r * 0.85
			cyl.height = h
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.95, 0.45, 0.2)
			mat.roughness = 0.25
			var inst := MeshInstance3D.new()
			inst.mesh = cyl
			inst.material_override = mat
			inst.position = pf_to_3d(center + Vector3(0, 0, h * 0.5))
			mechs_root.add_child(inst)
			mech_nodes[mid] = {"node": inst, "base_y": inst.position.y, "type": mtype}

		"Slingshot":
			var verts: Array = mech.get("vertices", [])
			var r := float(mech.get("post_radius", 0.006))
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.92, 0.78, 0.25)
			for i in range(verts.size()):
				var a := _read_vec3(verts[i])
				var b := _read_vec3(verts[(i + 1) % verts.size()])
				_add_segment_mesh(mechs_root, a + Vector3(0, 0, 0.013), b + Vector3(0, 0, 0.013), r, mat)

		"DropTarget", "StandupTarget":
			var pos := _read_vec3(mech.get("pos", [0, 0, 0.015]))
			var normal := _read_vec3(mech.get("normal", [0, -1, 0]))
			var w := float(mech.get("width", 0.026))
			var h := float(mech.get("height", 0.028))
			var t := float(mech.get("thickness", 0.006))
			var bm := BoxMesh.new()
			bm.size = Vector3(w, h, t)
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.95, 0.88, 0.4) if mtype == "DropTarget" else Color(0.2, 0.85, 0.95)
			var inst := MeshInstance3D.new()
			inst.mesh = bm
			inst.material_override = mat
			inst.position = pf_to_3d(pos)
			inst.rotation.y = atan2(normal.y, normal.x) - PI * 0.5
			mechs_root.add_child(inst)
			mech_nodes[mid] = {"node": inst, "base_y": inst.position.y, "height": h, "type": mtype}

		"DropPost":
			var pos := _read_vec3(mech.get("pos", [0, 0, 0]))
			var r := float(mech.get("radius", 0.009))
			var h := float(mech.get("height", 0.028))
			var cyl := CylinderMesh.new()
			cyl.top_radius = r
			cyl.bottom_radius = r
			cyl.height = h
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.95, 0.35, 0.4)
			var inst := MeshInstance3D.new()
			inst.mesh = cyl
			inst.material_override = mat
			inst.position = pf_to_3d(pos + Vector3(0, 0, h * 0.5))
			mechs_root.add_child(inst)
			mech_nodes[mid] = {"node": inst, "base_y": inst.position.y, "height": h, "type": mtype}

		"Plunger":
			var pos := _read_vec3(mech.get("pos", [0.4927, 0.06, 0.0135]))
			var r := float(mech.get("tip_radius", 0.009))
			var cyl := CylinderMesh.new()
			cyl.top_radius = r
			cyl.bottom_radius = r
			cyl.height = 0.065
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.85, 0.86, 0.9)
			mat.metallic = 0.7
			var inst := MeshInstance3D.new()
			inst.mesh = cyl
			inst.material_override = mat
			inst.rotation.x = PI * 0.5
			inst.position = pf_to_3d(pos)
			mechs_root.add_child(inst)
			mech_nodes[mid] = {"node": inst, "base_pos_pf": pos, "dir_pf": _read_vec3(mech.get("dir", [0, 1, 0])), "type": mtype}

		"CaptiveBall":
			var r := float(mech.get("ball_radius", BALL_RADIUS_DEFAULT))
			var sm := SphereMesh.new()
			sm.radius = r
			sm.height = r * 2.0
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.95, 0.78, 0.98)
			mat.metallic = 0.85
			mat.roughness = 0.12
			var inst := MeshInstance3D.new()
			inst.mesh = sm
			inst.material_override = mat
			mechs_root.add_child(inst)
			mech_nodes[mid] = {"node": inst, "type": mtype}

		"VerticalSpinner", "OneWayGate", "Diverter":
			var piv := _read_vec3(mech.get("pivot", [0, 0, 0.02]))
			var w := float(mech.get("width", mech.get("length", 0.032)))
			var h := float(mech.get("height", 0.026))
			var bm := BoxMesh.new()
			bm.size = Vector3(w, h, 0.004)
			var mat := StandardMaterial3D.new()
			mat.albedo_color = Color(0.82, 0.86, 0.92)
			mat.metallic = 0.85
			var inst := MeshInstance3D.new()
			inst.mesh = bm
			inst.material_override = mat
			inst.position = pf_to_3d(piv)
			mechs_root.add_child(inst)
			mech_nodes[mid] = {"node": inst, "type": mtype}


func _build_lamp_visual(lamp: Dictionary) -> void:
	var lid := str(lamp.get("id", ""))
	var kind := str(lamp.get("kind", "Insert"))
	var pos := _read_vec3(lamp.get("pos", [0, 0, 0.001]))
	var def_col_arr: Array = lamp.get("default_color", [1.0, 1.0, 1.0])
	var base_col := Color(
		float(def_col_arr[0]) if def_col_arr.size() > 0 else 1.0,
		float(def_col_arr[1]) if def_col_arr.size() > 1 else 1.0,
		float(def_col_arr[2]) if def_col_arr.size() > 2 else 1.0
	)

	var disc := CylinderMesh.new()
	disc.top_radius = 0.011 if kind == "Insert" else 0.008
	disc.bottom_radius = disc.top_radius
	disc.height = 0.003

	var mat := StandardMaterial3D.new()
	mat.albedo_color = base_col * 0.25
	mat.emission_enabled = true
	mat.emission = base_col
	mat.emission_energy_multiplier = 0.0

	var inst := MeshInstance3D.new()
	inst.mesh = disc
	inst.material_override = mat
	inst.position = pf_to_3d(pos)
	lamps_root.add_child(inst)

	var omni: OmniLight3D = null
	if kind == "Flasher" or kind == "Gi":
		omni = OmniLight3D.new()
		omni.light_color = base_col
		omni.light_energy = 0.0
		omni.omni_range = 0.42 if kind == "Gi" else 0.55
		omni.position = pf_to_3d(pos + Vector3(0, 0, 0.04))
		lamps_root.add_child(omni)

	lamp_nodes[lid] = {
		"mesh": inst,
		"mat": mat,
		"light": omni,
		"base_color": base_col,
		"kind": kind,
	}


# ---------------------------------------------------------------------------
# Snapshot Application
# ---------------------------------------------------------------------------

func _apply_snapshot(snap: Dictionary) -> void:
	# Cabinet mass-spring displacement
	if cabinet_root != null:
		var cab: Dictionary = snap.get("cabinet", {})
		cabinet_root.position = pf_vec_to_3d(_read_vec3(cab.get("offset", [0, 0, 0])))

	# Balls
	var active_ids: Dictionary = {}
	for b in snap.get("balls", []):
		if not bool(b.get("in_play", false)):
			continue
		var bid: int = int(b.get("id", 0))
		active_ids[bid] = true
		var node: MeshInstance3D = ball_nodes.get(bid, null)
		if node == null:
			node = MeshInstance3D.new()
			node.mesh = ball_mesh
			node.material_override = ball_material
			balls_root.add_child(node)
			ball_nodes[bid] = node
		node.visible = true
		node.position = pf_to_3d(_read_vec3(b.get("pos", [0, 0, 0.0135])))
		node.quaternion = pf_quat_to_3d(_read_quat(b.get("orientation", [0, 0, 0, 1])))

	for bid in ball_nodes.keys():
		if not active_ids.has(bid):
			(ball_nodes[bid] as MeshInstance3D).visible = false

	# Flippers
	for fl in snap.get("flippers", []):
		var fid := str(fl.get("id", ""))
		if flipper_pivots.has(fid):
			(flipper_pivots[fid] as Node3D).rotation.y = float(fl.get("angle_rad", 0.0))

	# Mechanisms
	for m in snap.get("mechanisms", []):
		var mid := str(m.get("id", ""))
		if not mech_nodes.has(mid):
			continue
		var entry: Dictionary = mech_nodes[mid]
		var mnode := entry["node"] as Node3D
		var mtype := str(entry["type"])
		match mtype:
			"PopBumper":
				mnode.position.y = float(entry["base_y"]) - float(m.get("position", 0.0))
			"DropTarget":
				var h := float(entry["height"])
				mnode.position.y = float(entry["base_y"]) - float(m.get("position", 0.0)) * h
			"DropPost":
				var h := float(entry["height"])
				mnode.position.y = float(entry["base_y"]) - (1.0 - float(m.get("position", 1.0))) * h
			"Plunger":
				var base_pf: Vector3 = entry["base_pos_pf"]
				var dir_pf: Vector3 = entry["dir_pf"]
				var disp := float(m.get("position", 0.0))
				mnode.position = pf_to_3d(base_pf - dir_pf * disp)
			"CaptiveBall":
				if m.has("pos_3d") and m["pos_3d"] != null:
					mnode.position = pf_to_3d(_read_vec3(m["pos_3d"]))
			"VerticalSpinner":
				mnode.rotation.x = float(m.get("angle_rad", 0.0))
			"OneWayGate", "Diverter":
				mnode.rotation.y = float(m.get("angle_rad", 0.0))

	# Lamps
	for l in snap.get("lamps", []):
		var lid := str(l.get("id", ""))
		if not lamp_nodes.has(lid):
			continue
		var lentry: Dictionary = lamp_nodes[lid]
		var mat := lentry["mat"] as StandardMaterial3D
		var intensity := clampf(float(l.get("intensity", 0.0)), 0.0, 2.0)
		var c_arr: Array = l.get("color", [1.0, 1.0, 1.0])
		var col := Color(
			float(c_arr[0]) if c_arr.size() > 0 else 1.0,
			float(c_arr[1]) if c_arr.size() > 1 else 1.0,
			float(c_arr[2]) if c_arr.size() > 2 else 1.0
		)
		mat.emission = col
		mat.emission_energy_multiplier = intensity * 3.0
		var omni = lentry["light"]
		if omni != null:
			(omni as OmniLight3D).light_color = col
			(omni as OmniLight3D).light_energy = intensity * (1.8 if lentry["kind"] == "Flasher" else 0.7)

	# Debug overlay & LCD HUD
	if debug_overlay != null and debug_overlay.has_method("update_from_snapshot"):
		debug_overlay.call("update_from_snapshot", snap)

	_refresh_lcd_from_snapshot(snap)


func _refresh_lcd_from_snapshot(snap: Dictionary) -> void:
	if lcd_overlay != null and lcd_overlay.has_method("update_from_snapshot"):
		var meta: Dictionary = table_pkg.get("meta", {})
		lcd_overlay.call("update_from_snapshot", snap, str(meta.get("name", "PINBALL 10KHZ")))
