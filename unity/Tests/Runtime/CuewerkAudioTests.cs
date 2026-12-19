// PlayMode check of the Unity binding (REQ-BIND-003): a cue plays through an AudioSource or straight to the
// device, beat events arrive, and a sound on the SFX bus ducks the Music bus.
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using NUnit.Framework;
using UnityEngine;
using UnityEngine.TestTools;

namespace Cuewerk.Tests
{
    public class CuewerkAudioTests
    {
        const string Kdl = @"cuewerk 1
bus ""Music"" { compressor sidechain=""SFX"" threshold=-30 ratio=8 attack=1 release=50; spectrum }
bus ""SFX""
sound ""boom"" ""boom.wav"" bus=""SFX""
cue ""loop"" bpm=120 bus=""Music"" {
    section ""a"" next=""a"" { part ""tone"" ""loop.wav"" }
    section ""b"" { part ""tone"" ""loop.wav"" }
}
";

        [UnityTest]
        public IEnumerator PlaysBeatsAndDucks([Values(false, true)] bool directOutput)
        {
            string dir = Path.Combine(Application.temporaryCachePath, "cuewerk_test");
            Directory.CreateDirectory(dir);
            WriteWav(Path.Combine(dir, "loop.wav"), 220, 2.0f, 0.3f); // one bar at 120 BPM
            WriteWav(Path.Combine(dir, "boom.wav"), 60, 1.0f, 0.9f);
            string kdl = Path.Combine(dir, "test.kdl");
            File.WriteAllText(kdl, Kdl);

            var go = new GameObject("cuewerk");
            go.SetActive(false); // so Awake runs after directOutput is set
            go.AddComponent<AudioSource>();
            var cw = go.AddComponent<CuewerkAudio>();
            cw.directOutput = directOutput;
            go.SetActive(true);
            var beats = new List<long>();
            var sections = new List<string>();
            long scheduled = -1;
            cw.OnBeat += (_, b, _) => beats.Add(b);
            cw.OnSection += (_, s, _) => sections.Add(s);
            cw.OnScheduled += (_, _, bar) => scheduled = bar;

            Assert.IsTrue(cw.LoadProject(kdl));
            int id = cw.Play("loop");
            Assert.Greater(id, 0);
            Assert.IsTrue(cw.GoAfter(id, "b", 2));
            yield return new WaitForSecondsRealtime(2.5f);
            float before = cw.Spectrum("Music", 8, 100, 1000).Max();
            cw.PlaySound("boom");
            yield return new WaitForSecondsRealtime(0.3f);
            float during = cw.Spectrum("Music", 8, 100, 1000).Max();
            yield return new WaitForSecondsRealtime(3.5f);
            Object.Destroy(go);

            Debug.Log($"cuewerk ({(directOutput ? "device" : "AudioSource")}): beats [{string.Join(", ", beats)}], Music {before:F3} then {during:F3}, scheduled {scheduled}, sections [{string.Join(", ", sections)}]");
            Assert.GreaterOrEqual(beats.Count, 8);
            Assert.AreEqual(Enumerable.Range(0, beats.Count).Select(i => (long)i), beats);
            Assert.Greater(before, 0.05f);
            Assert.Less(during, before * 0.5f);
            Assert.AreEqual(2, scheduled);
            Assert.Contains("b", sections);
        }

        static void WriteWav(string path, float hz, float secs, float amp)
        {
            const int rate = 48000;
            int n = (int)(rate * secs);
            using var w = new BinaryWriter(File.Create(path));
            w.Write("RIFF".ToCharArray()); w.Write(36 + n * 4); w.Write("WAVE".ToCharArray());
            w.Write("fmt ".ToCharArray()); w.Write(16); w.Write((short)1); w.Write((short)2);
            w.Write(rate); w.Write(rate * 4); w.Write((short)4); w.Write((short)16);
            w.Write("data".ToCharArray()); w.Write(n * 4);
            for (int i = 0; i < n; i++)
            {
                short v = (short)(amp * 32767 * Mathf.Sin(2 * Mathf.PI * hz * i / rate));
                w.Write(v); w.Write(v);
            }
        }
    }
}
