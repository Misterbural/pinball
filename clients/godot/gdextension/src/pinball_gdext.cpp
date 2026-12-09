// Godot 4.2+ C++ GDExtension bridge wrapping crates/pinball-ffi/include/pinball_ffi.h
// (AR-1, AR-3, HP-2). Zero table-specific or third-party IP references (PI-1).

#include "pinball_ffi.h"

#include <gdextension_interface.h>
#include <godot_cpp/classes/node.hpp>
#include <godot_cpp/core/class_db.hpp>
#include <godot_cpp/core/defs.hpp>
#include <godot_cpp/godot.hpp>
#include <godot_cpp/variant/array.hpp>
#include <godot_cpp/variant/dictionary.hpp>
#include <godot_cpp/variant/string.hpp>
#include <godot_cpp/variant/utility_functions.hpp>

#include <cstdint>
#include <mutex>
#include <string>
#include <vector>

namespace godot {

class PinballSimNode : public Node {
    GDCLASS(PinballSimNode, Node)

private:
    struct BufferedDofEvent {
        uint64_t tick = 0;
        uint64_t time_us = 0;
        uint32_t kind = 0;
        uint16_t number = 0;
        uint8_t state = 0;
        float intensity = 0.0f;
        uint32_t duration_ms = 0;
        std::string id;
    };

    PinballHandle *handle_ = nullptr;
    int64_t seed_ = 42;
    bool runtime_active_ = false;
    bool dof_enabled_ = true;

    std::mutex dof_mutex_;
    std::vector<BufferedDofEvent> dof_queue_;

    static void dof_callback_trampoline(const PinballDofEvent *event, void *user_data) {
        if (!event || !user_data) {
            return;
        }
        auto *self = static_cast<PinballSimNode *>(user_data);
        BufferedDofEvent rec;
        rec.tick = event->tick;
        rec.time_us = event->time_us;
        rec.kind = event->kind;
        rec.number = event->number;
        rec.state = event->state;
        rec.intensity = event->intensity;
        rec.duration_ms = event->duration_ms;
        rec.id = event->id ? event->id : "";

        std::lock_guard<std::mutex> lock(self->dof_mutex_);
        if (self->dof_queue_.size() < 2048) {
            self->dof_queue_.push_back(std::move(rec));
        }
    }

    void ensure_created() {
        if (!handle_) {
            create_sim(seed_);
        }
    }

protected:
    static void _bind_methods() {
        ClassDB::bind_method(D_METHOD("create_sim", "seed"), &PinballSimNode::create_sim, DEFVAL(42));
        ClassDB::bind_method(D_METHOD("destroy_sim"), &PinballSimNode::destroy_sim);
        ClassDB::bind_method(D_METHOD("load_table_json", "table_json"), &PinballSimNode::load_table_json);
        ClassDB::bind_method(D_METHOD("load_table_dir", "dir_path"), &PinballSimNode::load_table_dir);
        ClassDB::bind_method(
            D_METHOD("start_game", "num_players", "tournament"),
            &PinballSimNode::start_game,
            DEFVAL(1),
            DEFVAL(false)
        );
        ClassDB::bind_method(D_METHOD("push_input_json", "input_json"), &PinballSimNode::push_input_json);
        ClassDB::bind_method(D_METHOD("step_us", "dt_us"), &PinballSimNode::step_us);
        ClassDB::bind_method(
            D_METHOD("get_snapshot_json", "interp_alpha"),
            &PinballSimNode::get_snapshot_json,
            DEFVAL(0.0)
        );
        ClassDB::bind_method(D_METHOD("command_json", "command_json"), &PinballSimNode::command_json);
        ClassDB::bind_method(D_METHOD("last_error"), &PinballSimNode::last_error);

        ClassDB::bind_method(D_METHOD("runtime_start_10khz"), &PinballSimNode::runtime_start_10khz);
        ClassDB::bind_method(D_METHOD("runtime_stop_10khz"), &PinballSimNode::runtime_stop_10khz);
        ClassDB::bind_method(
            D_METHOD("runtime_push_input_json", "input_json"),
            &PinballSimNode::runtime_push_input_json
        );
        ClassDB::bind_method(
            D_METHOD("runtime_latest_snapshot_json"),
            &PinballSimNode::runtime_latest_snapshot_json
        );
        ClassDB::bind_method(
            D_METHOD("runtime_drain_audio_json"),
            &PinballSimNode::runtime_drain_audio_json
        );

        ClassDB::bind_method(D_METHOD("poll_dof_events"), &PinballSimNode::poll_dof_events);
        ClassDB::bind_method(D_METHOD("is_runtime_active"), &PinballSimNode::is_runtime_active);

        ClassDB::bind_method(D_METHOD("set_seed", "seed"), &PinballSimNode::set_seed);
        ClassDB::bind_method(D_METHOD("get_seed"), &PinballSimNode::get_seed);
        ADD_PROPERTY(PropertyInfo(Variant::INT, "seed"), "set_seed", "get_seed");

        ClassDB::bind_method(D_METHOD("set_dof_enabled", "enabled"), &PinballSimNode::set_dof_enabled);
        ClassDB::bind_method(D_METHOD("get_dof_enabled"), &PinballSimNode::get_dof_enabled);
        ADD_PROPERTY(PropertyInfo(Variant::BOOL, "dof_enabled"), "set_dof_enabled", "get_dof_enabled");

        ADD_SIGNAL(MethodInfo(
            "dof_event",
            PropertyInfo(Variant::INT, "kind"),
            PropertyInfo(Variant::INT, "number"),
            PropertyInfo(Variant::INT, "state"),
            PropertyInfo(Variant::FLOAT, "intensity"),
            PropertyInfo(Variant::INT, "duration_ms"),
            PropertyInfo(Variant::STRING, "id")
        ));
    }

public:
    PinballSimNode() = default;

    ~PinballSimNode() override {
        destroy_sim();
    }

    void _exit_tree() override {
        destroy_sim();
    }

    bool create_sim(int64_t seed) {
        destroy_sim();
        seed_ = seed;
        handle_ = pinball_create(static_cast<uint64_t>(seed));
        if (!handle_) {
            UtilityFunctions::push_error("pinball_create returned null");
            return false;
        }
        if (dof_enabled_) {
            pinball_set_dof_callback(handle_, &PinballSimNode::dof_callback_trampoline, this);
        }
        return true;
    }

    void destroy_sim() {
        if (handle_) {
            if (runtime_active_) {
                pinball_runtime_stop_10khz(handle_);
                runtime_active_ = false;
            }
            pinball_set_dof_callback(handle_, nullptr, nullptr);
            pinball_destroy(handle_);
            handle_ = nullptr;
        }
        std::lock_guard<std::mutex> lock(dof_mutex_);
        dof_queue_.clear();
    }

    int load_table_json(const String &table_json) {
        ensure_created();
        if (!handle_) {
            return -1;
        }
        const CharString utf8 = table_json.utf8();
        const int32_t rc = pinball_load_table_json(handle_, utf8.get_data());
        if (rc == 0) {
            runtime_active_ = false;
        }
        return static_cast<int>(rc);
    }

    int load_table_dir(const String &dir_path) {
        ensure_created();
        if (!handle_) {
            return -1;
        }
        const CharString utf8 = dir_path.utf8();
        const int32_t rc = pinball_load_table_dir(handle_, utf8.get_data());
        if (rc == 0) {
            runtime_active_ = false;
        }
        return static_cast<int>(rc);
    }

    int start_game(int num_players, bool tournament) {
        ensure_created();
        if (!handle_) {
            return -1;
        }
        const int clamped = num_players < 1 ? 1 : (num_players > 4 ? 4 : num_players);
        return static_cast<int>(
            pinball_start_game(handle_, static_cast<uint8_t>(clamped), tournament)
        );
    }

    int push_input_json(const String &input_json) {
        if (!handle_) {
            return -1;
        }
        const CharString utf8 = input_json.utf8();
        return static_cast<int>(pinball_push_input_json(handle_, utf8.get_data()));
    }

    int step_us(int64_t dt_us) {
        if (!handle_ || dt_us < 0) {
            return -1;
        }
        return static_cast<int>(pinball_step_us(handle_, static_cast<uint64_t>(dt_us)));
    }

    String get_snapshot_json(double interp_alpha) {
        if (!handle_) {
            return String();
        }
        const char *json = pinball_get_snapshot_json(handle_, interp_alpha);
        return json ? String::utf8(json) : String();
    }

    String command_json(const String &cmd_json) {
        if (!handle_) {
            return String();
        }
        const CharString utf8 = cmd_json.utf8();
        const char *out = pinball_command_json(handle_, utf8.get_data());
        return out ? String::utf8(out) : String();
    }

    String last_error() const {
        const char *err = pinball_last_error(handle_);
        return err ? String::utf8(err) : String();
    }

    int runtime_start_10khz() {
        ensure_created();
        if (!handle_) {
            return -1;
        }
        const int32_t rc = pinball_runtime_start_10khz(handle_);
        if (rc == 0) {
            runtime_active_ = true;
        }
        return static_cast<int>(rc);
    }

    int runtime_stop_10khz() {
        if (!handle_) {
            return -1;
        }
        const int32_t rc = pinball_runtime_stop_10khz(handle_);
        if (rc == 0) {
            runtime_active_ = false;
        }
        return static_cast<int>(rc);
    }

    int runtime_push_input_json(const String &input_json) {
        if (!handle_) {
            return -1;
        }
        const CharString utf8 = input_json.utf8();
        return static_cast<int>(pinball_runtime_push_input_json(handle_, utf8.get_data()));
    }

    String runtime_latest_snapshot_json() {
        if (!handle_) {
            return String();
        }
        const char *json = pinball_runtime_latest_snapshot_json(handle_);
        return json ? String::utf8(json) : String();
    }

    String runtime_drain_audio_json() {
        if (!handle_) {
            return String("[]");
        }
        const char *json = pinball_runtime_drain_audio_json(handle_);
        return json ? String::utf8(json) : String("[]");
    }

    Array poll_dof_events() {
        std::vector<BufferedDofEvent> batch;
        {
            std::lock_guard<std::mutex> lock(dof_mutex_);
            if (dof_queue_.empty()) {
                return Array();
            }
            batch.swap(dof_queue_);
        }

        Array out;
        for (const auto &ev : batch) {
            Dictionary d;
            d["tick"] = static_cast<int64_t>(ev.tick);
            d["time_us"] = static_cast<int64_t>(ev.time_us);
            d["kind"] = static_cast<int32_t>(ev.kind);
            d["number"] = static_cast<int32_t>(ev.number);
            d["state"] = static_cast<int32_t>(ev.state);
            d["intensity"] = ev.intensity;
            d["duration_ms"] = static_cast<int32_t>(ev.duration_ms);
            d["id"] = String::utf8(ev.id.c_str());
            out.push_back(d);

            emit_signal(
                "dof_event",
                static_cast<int32_t>(ev.kind),
                static_cast<int32_t>(ev.number),
                static_cast<int32_t>(ev.state),
                ev.intensity,
                static_cast<int32_t>(ev.duration_ms),
                String::utf8(ev.id.c_str())
            );
        }
        return out;
    }

    bool is_runtime_active() const {
        return runtime_active_;
    }

    void set_seed(int64_t seed) {
        seed_ = seed;
    }

    int64_t get_seed() const {
        return seed_;
    }

    void set_dof_enabled(bool enabled) {
        dof_enabled_ = enabled;
        if (handle_) {
            pinball_set_dof_callback(
                handle_,
                dof_enabled_ ? &PinballSimNode::dof_callback_trampoline : nullptr,
                dof_enabled_ ? this : nullptr
            );
        }
    }

    bool get_dof_enabled() const {
        return dof_enabled_;
    }
};

static void initialize_pinball_module(ModuleInitializationLevel p_level) {
    if (p_level != MODULE_INITIALIZATION_LEVEL_SCENE) {
        return;
    }
    ClassDB::register_class<PinballSimNode>();
}

static void uninitialize_pinball_module(ModuleInitializationLevel p_level) {
    if (p_level != MODULE_INITIALIZATION_LEVEL_SCENE) {
        return;
    }
}

} // namespace godot

extern "C" {

GDExtensionBool GDE_EXPORT pinball_gdext_init(
    GDExtensionInterfaceGetProcAddress p_get_proc_address,
    const GDExtensionClassLibraryPtr p_library,
    GDExtensionInitialization *r_initialization
) {
    godot::GDExtensionBinding::InitObject init_obj(p_get_proc_address, p_library, r_initialization);
    init_obj.register_initializer(godot::initialize_pinball_module);
    init_obj.register_terminator(godot::uninitialize_pinball_module);
    init_obj.set_minimum_library_initialization_level(
        godot::MODULE_INITIALIZATION_LEVEL_SCENE
    );
    return init_obj.init();
}

} // extern "C"
