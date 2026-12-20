// Plays a project sound at this transform's position, following it.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Cuewerk
{
    /// <summary>Plays a project sound here, panned and faded for the <see cref="CuewerkListener"/>, following
    /// this transform as it moves. A sound with <c>loop=#true</c> keeps going until <see cref="Stop"/>.</summary>
    [Icon("Packages/com.cuewerk.cuewerk/Editor/Icons/CuewerkSpeaker.png")]
    [AddComponentMenu("Cuewerk/Cuewerk Speaker")]
    public sealed class CuewerkSpeaker : MonoBehaviour
    {
        [CuewerkName("sound")] public string sound = "";
        [Tooltip("Play at Start.")]
        public bool playOnStart;
        [Tooltip("Seconds to fade out over when stopped or destroyed.")]
        public float fadeOut = 0.05f;

        /// <summary>Every sound this speaker played has ended.</summary>
        public event Action OnFinished;
        public bool IsPlaying => playing.Count > 0;

        readonly List<int> playing = new List<int>();
        CuewerkAudio subscribed;
        Vector3 at;

        void Start()
        {
            if (playOnStart) Play();
        }

        /// <summary>Plays the sound here (on top of any still playing). Returns its id, or -1.</summary>
        public int Play()
        {
            var audio = CuewerkAudio.Instance;
            if (subscribed != audio)
            {
                if (subscribed != null) subscribed.OnSoundEnded -= Ended;
                subscribed = audio;
                audio.OnSoundEnded += Ended;
            }
            at = transform.position;
            int id = audio.PlaySoundAt(sound, at);
            if (id >= 0) playing.Add(id);
            return id;
        }

        /// <summary>Stops every sound this speaker is playing, fading over <see cref="fadeOut"/>; <see cref="OnFinished"/> follows.</summary>
        public void Stop()
        {
            var audio = CuewerkAudio.Existing;
            if (audio == null) return;
            foreach (int id in playing) audio.StopSound(id, fadeOut);
        }

        void LateUpdate()
        {
            if (playing.Count == 0 || transform.position == at) return;
            at = transform.position;
            var audio = CuewerkAudio.Existing;
            if (audio == null) return;
            foreach (int id in playing) audio.MoveSound(id, at);
        }

        void OnDestroy()
        {
            Stop();
            if (subscribed != null) subscribed.OnSoundEnded -= Ended;
        }

        void Ended(int id)
        {
            if (playing.Remove(id) && playing.Count == 0) OnFinished?.Invoke();
        }
    }
}
