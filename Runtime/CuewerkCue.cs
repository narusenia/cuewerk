// Plays a cue or ambience from the scene.
using UnityEngine;

namespace Cuewerk
{
    /// <summary>Plays a cue or ambience while this component is alive. Drive it with <see cref="SetState"/> and
    /// <see cref="SetParam"/>, or anything else through <see cref="Player"/>.</summary>
    [Icon("Packages/com.cuewerk.cuewerk/Editor/Icons/CuewerkCue.png")]
    [AddComponentMenu("Cuewerk/Cuewerk Cue")]
    public sealed class CuewerkCue : MonoBehaviour
    {
        [Tooltip("The cue or ambience to play.")]
        [CuewerkName("cue", "ambience")] public string cue = "";
        [Tooltip("Play at Start.")]
        public bool playOnStart = true;
        [Tooltip("State to switch to when it starts; empty for none.")]
        [CuewerkName("state", Scope = "cue")] public string startState = "";

        /// <summary>The playing player, for every other call (Go, Stinger, WaitForBar, events...); null when stopped.</summary>
        public CuewerkPlayer Player => player != null && player.IsPlaying ? player : null;
        CuewerkPlayer player;

        void Start()
        {
            if (playOnStart) Play();
        }

        void OnDestroy() => Stop();

        /// <summary>Starts the cue (again, if it was playing).</summary>
        public bool Play()
        {
            Stop();
            player = CuewerkAudio.Instance.PlayCue(cue);
            if (player == null) return false;
            if (!string.IsNullOrEmpty(startState)) player.SetState(startState);
            return true;
        }

        public void Stop()
        {
            if (Player != null && CuewerkAudio.Existing != null) player.Stop();
            player = null;
        }

        public bool SetState(string state) => Player != null && player.SetState(state);
        public bool SetParam(string param, float value) => Player != null && player.SetParam(param, value);
    }
}
