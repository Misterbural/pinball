extends Node3D
class_name DebugOverlay3D

## 3D Physics Diagnostics Overlay for Godot 4 (UX-12).
## Renders ball velocity, angular spin, contact points/normals, impulses, and trajectory preview.

var enabled: bool = false
var table_width: float = 0.51435
var table_length: float = 1.0668

var mesh_inst: MeshInstance3D
var imm_mesh: ImmediateMesh
var mat: StandardMaterial3D


func _ready() -> void:
	imm_mesh = ImmediateMesh.new()
	mat = StandardMaterial3D.new()
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.vertex_color_use_as_albedo = true
	mat.no_depth_test = true

	mesh_inst = MeshInstance3D.new()
	mesh_inst.mesh = imm_mesh
	mesh_inst.material_override = mat
	mesh_inst.visible = enabled
	add_child(mesh_inst)


func set_dimensions(width: float, length: float) -> void:
	table_width = width
	table_length = length


func toggle_enabled() -> void:
	set_enabled(not enabled)


func set_enabled(on: bool) -> void:
	enabled = on
	if mesh_inst != null:
		mesh_inst.visible = enabled
		if not enabled and imm_mesh != null:
			imm_mesh.clear_surfaces()


func _read_vec3(v) -> Vector3:
	if typeof(v) == TYPE_ARRAY and v.size() >= 3:
		return Vector3(float(v[0]), float(v[1]), float(v[2]))
	if typeof(v) == TYPE_DICTIONARY:
		return Vector3(float(v.get("x", 0.0)), float(v.get("y", 0.0)), float(v.get("z", 0.0)))
	return Vector3.ZERO


func _pf_to_3d(pf: Vector3) -> Vector3:
	return Vector3(pf.x - 0.5 * table_width, pf.z, 0.5 * table_length - pf.y)


func _pf_vec_to_3d(pf: Vector3) -> Vector3:
	return Vector3(pf.x, pf.z, -pf.y)


func update_from_snapshot(snap: Dictionary) -> void:
	if not enabled or imm_mesh == null:
		return
	imm_mesh.clear_surfaces()

	var lines: Array = [] # Array of [Vector3 a, Vector3 b, Color c]

	# 1. Ball Velocity (cyan) and Angular Velocity (amber)
	for b in snap.get("balls", []):
		if not bool(b.get("in_play", false)):
			continue
		var p := _pf_to_3d(_read_vec3(b.get("pos", [0, 0, 0.0135])))
		var vel := _pf_vec_to_3d(_read_vec3(b.get("vel", [0, 0, 0])))
		if vel.length() > 0.02:
			lines.append([p, p + vel * 0.06, Color(0.13, 0.83, 0.93)])
		var omega := _pf_vec_to_3d(_read_vec3(b.get("omega", [0, 0, 0])))
		if omega.length() > 0.5:
			lines.append([p, p + omega * 0.0018, Color(0.96, 0.62, 0.04)])

	var dbg: Dictionary = snap.get("debug", {})

	# 2. Contacts & Normals (emerald)
	for c in dbg.get("contacts", []):
		var cp := _pf_to_3d(_read_vec3(c.get("point", [0, 0, 0])))
		var cn := _pf_vec_to_3d(_read_vec3(c.get("normal", [0, 0, 1])))
		var scale := 0.03 + float(c.get("normal_impulse", 0.0)) * 0.35
		lines.append([cp, cp + cn.normalized() * clampf(scale, 0.02, 0.2), Color(0.06, 0.72, 0.5)])

	# 3. Impulses (rose)
	for imp in dbg.get("impulses", []):
		var ip := _pf_to_3d(_read_vec3(imp.get("pos", [0, 0, 0])))
		var iv := _pf_vec_to_3d(_read_vec3(imp.get("impulse", [0, 0, 0])))
		if iv.length() > 1e-4:
			lines.append([ip, ip + iv * 0.4, Color(0.98, 0.44, 0.52)])

	# 4. Trajectory preview polyline (sky)
	var traj: Array = dbg.get("trajectory_preview", [])
	for i in range(traj.size() - 1):
		var a := _pf_to_3d(_read_vec3(traj[i])) + Vector3(0, 0.002, 0)
		var b := _pf_to_3d(_read_vec3(traj[i + 1])) + Vector3(0, 0.002, 0)
		lines.append([a, b, Color(0.22, 0.74, 0.97)])

	if lines.is_empty():
		return

	imm_mesh.surface_begin(Mesh.PRIMITIVE_LINES)
	for seg in lines:
		imm_mesh.surface_set_color(seg[2])
		imm_mesh.surface_add_vertex(seg[0])
		imm_mesh.surface_set_color(seg[2])
		imm_mesh.surface_add_vertex(seg[1])
	imm_mesh.surface_end()
