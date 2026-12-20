// Unity binding (REQ-BIND-003, ADR-0012): cuewerk renders into this AudioSource from OnAudioFilterRead.
using System;
using System.Collections.Generic;
using System.Text;
using UnityEngine;

namespace Cuewerk
{
    /// <summary>
    /// Plays cuewerk projects through this GameObject's AudioSource. Call <see cref="LoadProject"/>, then
    /// <see cref="Play"/> cues and drive them by state, param or direct calls. Events fire from Update when they
    /// are heard, with the heard time they happened at (on the <see cref="HeardTime"/> scale).
    /// </summary>
    [RequireComponent(typeof(AudioSource))]
    public sealed unsafe class CuewerkAudio : MonoBehaviour
    {
        const uint Beat = 0, Bar = 1, Section = 2, Marker = 3, Scheduled = 4, Due = 5, Ended = 6;

        /// <summary>(player, beat counted from 0 at the cue start, heard time)</summary>
        public event Action<int, long, double> OnBeat;
        public event Action<int, long, double> OnBar;
        public event Action<int, string, double> OnSection;
        public event Action<int, string, double> OnMarker;
        /// <summary>(player, section, bar): a section switch was scheduled for the head of that bar.</summary>
        public event Action<int, string, long> OnScheduled;
        /// <summary>(player, token, heard time) from <see cref="AtBar"/>.</summary>
        public event Action<int, long, double> OnDue;
        public event Action<int> OnEnded;
        /// <summary>The project was reloaded after a save (<see cref="hotReload"/>): null, or why the old content plays on.</summary>
        public event Action<string> OnReloaded;

        public enum OutputMode { Auto, Engine, Device }

        /// <summary>Where the sound goes (read in Awake). Engine: through this AudioSource. Device: straight to the OS
        /// default device. Auto: Device on Windows and Android, where Unity's own output was measured at about 85 ms
        /// with a clock off by up to 5 ms (Windows) or rendering in bursts (a Pixel 6); Engine elsewhere.</summary>
        public OutputMode output = OutputMode.Auto;

        /// <summary>Frames per device callback for device output; 0 picks 192 on Android and the OS default elsewhere.</summary>
        public int bufferFrames;

        /// <summary>With device output on Windows, take the device alone (WASAPI exclusive mode): about 6 ms instead
        /// of about 31 ms, while other applications' sound is held off. Falls back to shared mode if refused.
        /// Best offered to players as a setting.</summary>
        public bool exclusiveMode;

        /// <summary>Reload the project when its KDL or a sound file is saved, keeping playing cues where they are.
        /// Works only in development builds and the editor.</summary>
        public bool hotReload = true;
        bool debugBuild;

        CwSystem* sys;
        CwEngine* engine;
        readonly object gate = new object();
        readonly CwEvent[] polled = new CwEvent[512];
        readonly List<CwEvent> pending = new List<CwEvent>();
        readonly byte[] nameBuf = new byte[256];
        double rate;

        void Awake()
        {
            debugBuild = Debug.isDebugBuild;
            bool android = Application.platform == RuntimePlatform.Android;
            bool windows = Application.platform == RuntimePlatform.WindowsPlayer || Application.platform == RuntimePlatform.WindowsEditor;
            if (output == OutputMode.Device || (output == OutputMode.Auto && (android || windows)))
            {
                // shortcut: 192 frames (4 bursts of 48) suits a Pixel 6; measure other devices' bursts.
                int frames = bufferFrames > 0 ? bufferFrames : android ? 192 : 0;
                sys = NativeMethods.cw_new_device((uint)frames, exclusiveMode);
                if (sys == null) Debug.LogError("cuewerk: no output device; using the AudioSource");
            }
            if (sys == null)
            {
                sys = NativeMethods.cw_new((uint)AudioSettings.outputSampleRate);
                engine = NativeMethods.cw_take_engine(sys);
            }
            rate = NativeMethods.cw_rate(sys);
            if (engine == null) return;
            var source = GetComponent<AudioSource>();
            source.loop = true;
            if (!source.isPlaying) source.Play();
        }

        // Audio thread: no allocation here.
        void OnAudioFilterRead(float[] data, int channels)
        {
            lock (gate)
            {
                if (engine == null) return;
                fixed (float* p = data) NativeMethods.cw_render(engine, p, data.Length / channels, channels);
            }
        }

        void Update()
        {
            if (sys == null) return;
            if (engine != null)
            {
                AudioSettings.GetDSPBufferSize(out int length, out int buffers);
                // shortcut: Unity reports no output latency; the DSP buffers are the part it controls. Refine per device in v0.4.
                NativeMethods.cw_set_output_latency(sys, (double)length * buffers / rate);
            }
            if (hotReload && debugBuild)
            {
                int r = NativeMethods.cw_reload(sys);
                if (r != 0)
                {
                    string error = r < 0 ? LastError() : null;
                    if (error != null) Debug.LogWarning("cuewerk: reload failed, the old content plays on: " + error);
                    OnReloaded?.Invoke(error);
                }
            }
            int n;
            fixed (CwEvent* p = polled) n = NativeMethods.cw_poll(sys, p, polled.Length);
            for (int i = 0; i < n; i++) pending.Add(polled[i]);
            double now = NativeMethods.cw_heard_time(sys);
            int due = 0;
            while (due < pending.Count && pending[due].frame / rate <= now) due++;
            for (int i = 0; i < due; i++) Emit(pending[i]);
            pending.RemoveRange(0, due);
        }

        void OnDestroy()
        {
            lock (gate)
            {
                if (engine != null) NativeMethods.cw_free_engine(engine);
                engine = null;
            }
            if (sys != null) NativeMethods.cw_free(sys);
            sys = null;
        }

        void Emit(CwEvent e)
        {
            int p = (int)e.player;
            double t = e.frame / rate;
            switch (e.kind)
            {
                case Beat: OnBeat?.Invoke(p, e.value, t); break;
                case Bar: OnBar?.Invoke(p, e.value, t); break;
                case Section: OnSection?.Invoke(p, SectionName(e.player, e.index), t); break;
                case Marker: OnMarker?.Invoke(p, MarkerName(e.player, (int)e.value, e.index), t); break;
                case Scheduled: OnScheduled?.Invoke(p, SectionName(e.player, e.index), e.value); break;
                case Due: OnDue?.Invoke(p, e.value, t); break;
                case Ended: OnEnded?.Invoke(p); break;
            }
        }

        string SectionName(uint player, int section)
        {
            fixed (byte* b = nameBuf)
            {
                int n = NativeMethods.cw_section_name(sys, player, section, b, nameBuf.Length);
                return Encoding.UTF8.GetString(nameBuf, 0, Math.Min(n, nameBuf.Length));
            }
        }

        string MarkerName(uint player, int section, int marker)
        {
            fixed (byte* b = nameBuf)
            {
                int n = NativeMethods.cw_marker_name(sys, player, section, marker, b, nameBuf.Length);
                return Encoding.UTF8.GetString(nameBuf, 0, Math.Min(n, nameBuf.Length));
            }
        }

        string LastError()
        {
            fixed (byte* b = nameBuf)
            {
                int n = NativeMethods.cw_last_error(sys, b, nameBuf.Length);
                return Encoding.UTF8.GetString(nameBuf, 0, Math.Min(n, nameBuf.Length));
            }
        }

        bool Check(int result)
        {
            if (result == 0) return true;
            Debug.LogError("cuewerk: " + LastError());
            return false;
        }

        static byte[] Utf8(string s) => Encoding.UTF8.GetBytes(s ?? "");

        /// <summary>Sets the key for cwpacks encrypted with a key (32 bytes; null clears it). Call it before
        /// <see cref="LoadProject"/>.</summary>
        public void SetPackKey(byte[] key)
        {
            if (key != null && key.Length != 32) throw new System.ArgumentException("a pack key is 32 bytes", nameof(key));
            fixed (byte* p = key) NativeMethods.cw_set_pack_key(sys, key == null ? null : p);
        }

        /// <summary>Loads a project file (KDL, or a .cwp from <c>cuewerk pack</c>) by absolute path and switches
        /// the buses and sounds to it.</summary>
        public bool LoadProject(string path)
        {
            var b = Utf8(path);
            fixed (byte* p = b) return Check(NativeMethods.cw_load_project(sys, p, b.Length));
        }

        /// <summary>Starts a cue from the loaded project. Returns its player id, or -1.</summary>
        public int Play(string cue)
        {
            var b = Utf8(cue);
            long id;
            fixed (byte* p = b) id = NativeMethods.cw_play(sys, p, b.Length);
            if (id < 0) Debug.LogError("cuewerk: " + LastError());
            return (int)id;
        }

        public bool Stop(int player) => Check(NativeMethods.cw_stop(sys, (uint)player));

        public bool SetState(int player, string state)
        {
            var b = Utf8(state);
            fixed (byte* p = b) return Check(NativeMethods.cw_set_state(sys, (uint)player, p, b.Length));
        }

        public bool SetParam(int player, string param, float value)
        {
            var b = Utf8(param);
            fixed (byte* p = b) return Check(NativeMethods.cw_set_param(sys, (uint)player, p, b.Length, value));
        }

        /// <summary>Moves to a section at <paramref name="timing"/>: "" (the section's exit), now, beat, bar, end or "every N".</summary>
        public bool Go(int player, string section, string timing = "", double fadeBeats = 0)
        {
            byte[] s = Utf8(section), t = Utf8(timing);
            fixed (byte* sp = s) fixed (byte* tp = t)
                return Check(NativeMethods.cw_go(sys, (uint)player, sp, s.Length, tp, t.Length, fadeBeats));
        }

        /// <summary>Moves to a section at the first allowed boundary at or after <paramref name="earliestBar"/>; the bar arrives in <see cref="OnScheduled"/>.</summary>
        public bool GoAfter(int player, string section, long earliestBar, string timing = "")
        {
            byte[] s = Utf8(section), t = Utf8(timing);
            fixed (byte* sp = s) fixed (byte* tp = t)
                return Check(NativeMethods.cw_go_after(sys, (uint)player, sp, s.Length, earliestBar, tp, t.Length));
        }

        public bool SetPart(int player, string part, bool on, double fadeBeats = 0, string timing = "")
        {
            byte[] s = Utf8(part), t = Utf8(timing);
            fixed (byte* sp = s) fixed (byte* tp = t)
                return Check(NativeMethods.cw_set_part(sys, (uint)player, sp, s.Length, on, fadeBeats, tp, t.Length));
        }

        public bool Stinger(int player, string stinger, string timing = "")
        {
            byte[] s = Utf8(stinger), t = Utf8(timing);
            fixed (byte* sp = s) fixed (byte* tp = t)
                return Check(NativeMethods.cw_stinger(sys, (uint)player, sp, s.Length, tp, t.Length));
        }

        public bool Duck(int player, float db, double holdBeats, double releaseBeats, string timing = "")
        {
            var t = Utf8(timing);
            fixed (byte* tp = t) return Check(NativeMethods.cw_duck(sys, (uint)player, db, holdBeats, releaseBeats, tp, t.Length));
        }

        /// <summary>Fires <see cref="OnDue"/> with <paramref name="token"/> when the head of <paramref name="bar"/> is heard.</summary>
        public bool AtBar(int player, long bar, long token) => Check(NativeMethods.cw_at_bar(sys, (uint)player, bar, (ulong)token));

        /// <summary>Jumps to <paramref name="secs"/> of song time along the default path (e.g. to skip the intro).</summary>
        public bool Seek(int player, double secs) => Check(NativeMethods.cw_seek(sys, (uint)player, secs));

        public bool PlaySound(string sound)
        {
            var b = Utf8(sound);
            fixed (byte* p = b) return Check(NativeMethods.cw_play_sound(sys, p, b.Length));
        }

        /// <summary>Plays a sound at a world position, panned and faded for the listener (see <see cref="SetListener"/>).
        /// Returns an id for <see cref="MoveSound"/>, or -1.</summary>
        public int PlaySoundAt(string sound, Vector3 position)
        {
            var b = Utf8(sound);
            int id;
            fixed (byte* p = b) id = NativeMethods.cw_play_sound_at(sys, p, b.Length, position.x, position.y, position.z);
            if (id < 0) Check(id);
            return id;
        }

        /// <summary>Moves a sound from <see cref="PlaySoundAt"/>; nothing happens once it has ended.</summary>
        public bool MoveSound(int id, Vector3 position) =>
            Check(NativeMethods.cw_move_sound(sys, id, position.x, position.y, position.z));

        /// <summary>Where the listener is and which way is its right, e.g. <c>SetListener(cam.position, cam.right)</c>.</summary>
        public void SetListener(Vector3 position, Vector3 right) =>
            NativeMethods.cw_set_listener(sys, position.x, position.y, position.z, right.x, right.y, right.z);

        public bool SetProjectParam(string param, float value)
        {
            var b = Utf8(param);
            fixed (byte* p = b) return Check(NativeMethods.cw_set_project_param(sys, p, b.Length, value));
        }

        public bool SetBusVolume(string bus, float db)
        {
            var b = Utf8(bus);
            fixed (byte* p = b) return Check(NativeMethods.cw_set_bus_volume(sys, p, b.Length, db));
        }

        /// <summary>Band levels (about 1.0 for a full-scale sine) of a bus with a spectrum effect.</summary>
        public float[] Spectrum(string bus, int count, float lowHz, float highHz)
        {
            var b = Utf8(bus);
            var result = new float[Math.Max(count, 1)];
            fixed (byte* p = b) fixed (float* o = result)
                if (!Check(NativeMethods.cw_spectrum(sys, p, b.Length, result.Length, lowHz, highHz, o))) return new float[0];
            return result;
        }

        /// <summary>The output latency the clock takes off, in seconds: reported by the device with device output, else estimated from Unity's DSP buffers.</summary>
        public double OutputLatency => sys == null ? 0 : NativeMethods.cw_output_latency(sys);

        /// <summary>Seconds of audio heard now (output latency and offset taken off).</summary>
        public double HeardTime => sys == null ? 0 : NativeMethods.cw_heard_time(sys);

        /// <summary>Song seconds of a player as heard now; -1 before its first event.</summary>
        public double SongTime(int player) => NativeMethods.cw_song_time(sys, (uint)player);

        /// <summary>The player's calibration offset in seconds; positive means notes come later.</summary>
        public void SetOffset(double secs) => NativeMethods.cw_set_offset(sys, secs);

        /// <summary>Offset that cancels the median tap error against a click (taps in beats).</summary>
        public static double CalibrationOffset(double[] taps, double clickBpm)
        {
            fixed (double* p = taps) return NativeMethods.cw_calibration_offset(p, taps.Length, clickBpm);
        }
    }
}
