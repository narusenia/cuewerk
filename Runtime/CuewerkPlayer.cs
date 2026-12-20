// One playing cue or ambience as an object (REQ-BIND-003): calls and events without player ids.
using System;
using System.Collections.Generic;
using UnityEngine;

namespace Cuewerk
{
    /// <summary>
    /// One playing cue or ambience, from <see cref="CuewerkAudio.PlayCue"/> or a <see cref="CuewerkCue"/>. Its
    /// events carry no player id. <c>yield return player.WaitForBar(16)</c> waits in a coroutine until bar 16 is heard.
    /// </summary>
    public sealed class CuewerkPlayer
    {
        const uint Beat = 0, Bar = 1, Section = 2, Marker = 3, Scheduled = 4, Due = 5, Ended = 6;
        // Tokens at or above this are WaitForBar's own; AtBar tokens stay below it.
        const long WaitTokens = 1L << 62;

        readonly CuewerkAudio audio;
        readonly Dictionary<long, Wait> waits = new Dictionary<long, Wait>();
        long nextWait;

        /// <summary>The player id, for <see cref="CuewerkAudio"/>'s own methods.</summary>
        public int Id { get; }
        /// <summary>False once it has ended or was stopped.</summary>
        public bool IsPlaying { get; private set; } = true;

        /// <summary>(beat counted from 0 at the cue start, heard time)</summary>
        public event Action<long, double> OnBeat;
        public event Action<long, double> OnBar;
        public event Action<string, double> OnSection;
        public event Action<string, double> OnMarker;
        /// <summary>(section, bar): a section switch was scheduled for the head of that bar.</summary>
        public event Action<string, long> OnScheduled;
        /// <summary>(token, heard time) from <see cref="AtBar"/>.</summary>
        public event Action<long, double> OnDue;
        public event Action OnEnded;

        internal CuewerkPlayer(CuewerkAudio audio, int id)
        {
            this.audio = audio;
            Id = id;
        }

        bool Alive => audio != null;

        public bool SetState(string state) => Alive && audio.SetState(Id, state);
        public bool SetParam(string param, float value) => Alive && audio.SetParam(Id, param, value);
        /// <summary>Moves to a section at <paramref name="timing"/>: "" (the section's exit), now, beat, bar, end or "every N".</summary>
        public bool Go(string section, string timing = "", double fadeBeats = 0) => Alive && audio.Go(Id, section, timing, fadeBeats);
        public bool GoAfter(string section, long earliestBar, string timing = "") => Alive && audio.GoAfter(Id, section, earliestBar, timing);
        public bool SetPart(string part, bool on, double fadeBeats = 0, string timing = "") => Alive && audio.SetPart(Id, part, on, fadeBeats, timing);
        public bool Stinger(string stinger, string timing = "") => Alive && audio.Stinger(Id, stinger, timing);
        public bool Duck(float db, double holdBeats, double releaseBeats, string timing = "") => Alive && audio.Duck(Id, db, holdBeats, releaseBeats, timing);
        public bool Seek(double secs) => Alive && audio.Seek(Id, secs);
        public bool Stop() => Alive && audio.Stop(Id);
        /// <summary>Song seconds as heard now; -1 before the first event.</summary>
        public double SongTime => Alive ? audio.SongTime(Id) : -1;

        /// <summary>Raises <see cref="OnDue"/> with <paramref name="token"/> (below 2^62) when the head of
        /// <paramref name="bar"/> is heard.</summary>
        public bool AtBar(long bar, long token)
        {
            if (token >= WaitTokens) throw new ArgumentOutOfRangeException(nameof(token), "AtBar tokens must be below 2^62");
            return Alive && audio.AtBar(Id, bar, token);
        }

        /// <summary>For a coroutine: <c>yield return player.WaitForBar(16)</c> goes on when the head of bar 16 is
        /// heard (at once if it has passed, or when the player ends).</summary>
        public CustomYieldInstruction WaitForBar(long bar)
        {
            var w = new Wait();
            if (!IsPlaying || !Alive) return w.Done();
            long token = WaitTokens + nextWait++;
            waits[token] = w;
            if (!audio.AtBar(Id, bar, token))
            {
                waits.Remove(token);
                w.Done();
            }
            return w;
        }

        internal void Deliver(uint kind, long value, string name, double time)
        {
            switch (kind)
            {
                case Beat: OnBeat?.Invoke(value, time); break;
                case Bar: OnBar?.Invoke(value, time); break;
                case Section: OnSection?.Invoke(name, time); break;
                case Marker: OnMarker?.Invoke(name, time); break;
                case Scheduled: OnScheduled?.Invoke(name, value); break;
                case Due:
                    if (value >= WaitTokens)
                    {
                        if (waits.Remove(value, out var w)) w.Done();
                    }
                    else OnDue?.Invoke(value, time);
                    break;
                case Ended:
                    IsPlaying = false;
                    // Nothing more will come: let every wait go on.
                    foreach (var w in waits.Values) w.Done();
                    waits.Clear();
                    OnEnded?.Invoke();
                    break;
            }
        }

        sealed class Wait : CustomYieldInstruction
        {
            bool done;
            public override bool keepWaiting => !done;
            public Wait Done()
            {
                done = true;
                return this;
            }
        }
    }
}
