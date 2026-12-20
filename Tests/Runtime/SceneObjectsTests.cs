// PlayMode check of the scene components: a CuewerkCue plays from the CuewerkAudio's project file, a coroutine
// waits for a bar, a CuewerkZone switches a state when the listener is inside it, and a looping CuewerkSpeaker
// fades with distance and reports when stopped. Also the name listing the editor's pickers use.
using System.Collections;
using System.IO;
using System.Linq;
using NUnit.Framework;
using UnityEngine;
using UnityEngine.TestTools;

namespace Cuewerk.Tests
{
    public class SceneObjectsTests
    {
        const string Kdl = @"cuewerk 1
bus ""SFX"" { spectrum }
sound ""hum"" ""hum.wav"" bus=""SFX"" loop=#true near=1 far=20
cue ""loop"" bpm=120 {
    section ""a"" next=""a"" { part ""tone"" ""loop.wav"" }
    section ""b"" next=""a"" { part ""tone"" ""loop.wav"" }
    state ""to_b"" section=""b"" at=""bar""
}
";

        [UnityTest]
        public IEnumerator SceneComponentsPlay()
        {
            string dir = Path.Combine(Application.temporaryCachePath, "cuewerk_scene_test");
            Directory.CreateDirectory(dir);
            CuewerkAudioTests.WriteWav(Path.Combine(dir, "loop.wav"), 330, 2.0f, 0.3f);
            CuewerkAudioTests.WriteWav(Path.Combine(dir, "hum.wav"), 220, 0.5f, 0.5f);
            string kdl = Path.Combine(dir, "test.kdl");
            File.WriteAllText(kdl, Kdl);

            var names = CuewerkAudio.ProjectNames(kdl);
            StringAssert.Contains("sound\t\thum\n", names);
            StringAssert.Contains("state\tloop\tto_b\n", names);

            var root = new GameObject("cuewerk");
            root.SetActive(false);
            root.AddComponent<AudioSource>();
            var audio = root.AddComponent<CuewerkAudio>();
            audio.output = CuewerkAudio.OutputMode.Engine;
            audio.projectFile = kdl;
            root.SetActive(true);
            Assert.AreSame(audio, CuewerkAudio.Instance);

            new GameObject("listener", typeof(CuewerkListener));
            var cueObject = new GameObject("music");
            cueObject.SetActive(false);
            var cue = cueObject.AddComponent<CuewerkCue>();
            cue.cue = "loop";
            cueObject.SetActive(true);
            var zone = new GameObject("zone").AddComponent<CuewerkZone>();
            zone.target = cue;
            zone.enterState = "to_b";
            var speakerObject = new GameObject("speaker");
            speakerObject.transform.position = new Vector3(5, 0, 0);
            speakerObject.SetActive(false);
            var speaker = speakerObject.AddComponent<CuewerkSpeaker>();
            speaker.sound = "hum";
            speaker.playOnStart = true;
            speakerObject.SetActive(true);
            bool finished = false;
            speaker.OnFinished += () => finished = true;

            yield return null; // Start runs
            var player = cue.Player;
            Assert.IsNotNull(player);
            int beats = 0;
            string scheduled = "";
            player.OnBeat += (_, _) => beats++;
            player.OnScheduled += (s, _) => scheduled = s;

            yield return new WaitForSecondsRealtime(1.0f);
            float near = audio.Spectrum("SFX", 8, 100, 1000).Max();
            speakerObject.transform.position = new Vector3(50, 0, 0); // beyond far: silent
            yield return new WaitForSecondsRealtime(0.5f);
            float far = audio.Spectrum("SFX", 8, 100, 1000).Max();
            speaker.Stop();
            yield return player.WaitForBar(2);
            double waited = player.SongTime;
            // A restart: the zone sends its state to the new player.
            string first = scheduled;
            scheduled = "";
            cue.Play();
            var restarted = cue.Player;
            restarted.OnScheduled += (s, _) => scheduled = s;
            yield return new WaitForSecondsRealtime(1.0f);
            Object.Destroy(speakerObject);
            Object.Destroy(cueObject);
            Object.Destroy(zone.gameObject);
            Object.Destroy(root);

            Debug.Log($"cuewerk scene: beats {beats}, scheduled {scheduled}, waited until {waited:F3}, speaker {near:F3} near then {far:F4} far, finished {finished}");
            Assert.Greater(beats, 4);
            Assert.AreEqual("b", first);
            Assert.AreEqual("b", scheduled);
            Assert.AreEqual(4.0, waited, 0.2);
            Assert.Greater(near, 0.05f);
            Assert.Less(far, 0.001f);
            Assert.IsTrue(finished);
        }
    }
}
