// Drives a CuewerkCue by how close the listener is.
using UnityEngine;

namespace Cuewerk
{
    /// <summary>A sphere that drives a <see cref="CuewerkCue"/> by how close the listener is: <see cref="param"/>
    /// goes from 1 within <see cref="radius"/> to 0 at <c>radius + blend</c>, and states switch when the listener
    /// crosses <see cref="radius"/>.</summary>
    [Icon("Packages/com.cuewerk.cuewerk/Editor/Icons/CuewerkZone.png")]
    [AddComponentMenu("Cuewerk/Cuewerk Zone")]
    public sealed class CuewerkZone : MonoBehaviour
    {
        [Tooltip("The CuewerkCue to drive.")]
        public CuewerkCue target;
        [Tooltip("The cue's parameter to set from 0 (far) to 1 (inside); empty for none.")]
        [CuewerkName("param", Scope = "target.cue")] public string param = "";
        public float radius = 5;
        [Tooltip("Distance outside the radius over which the parameter falls to 0.")]
        public float blend = 5;
        [Tooltip("State when the listener comes inside the radius; empty for none.")]
        [CuewerkName("state", Scope = "target.cue")] public string enterState = "";
        [Tooltip("State when it leaves; empty for none.")]
        [CuewerkName("state", Scope = "target.cue")] public string exitState = "";

        bool inside;
        float value = -1;
        // The player the value and state were last sent to.
        CuewerkPlayer applied;

        void Update()
        {
            var audio = CuewerkAudio.Existing;
            var player = target == null ? null : target.Player;
            if (player == null || audio == null) return;
            float d = Vector3.Distance(transform.position, audio.ListenerPosition);
            float v = Value(d, radius, blend);
            if (player != applied)
            {
                // A new (or restarted) cue: send the current value and state again.
                applied = player;
                value = -1;
                inside = d > radius;
            }
            if (!string.IsNullOrEmpty(param) && Mathf.Abs(v - value) > 1e-4f)
            {
                value = v;
                target.SetParam(param, v);
            }
            bool now = d <= radius;
            if (now == inside) return;
            inside = now;
            string state = now ? enterState : exitState;
            if (!string.IsNullOrEmpty(state)) target.SetState(state);
        }

        /// <summary>1 within <paramref name="radius"/>, falling in a straight line to 0 at radius + blend.</summary>
        public static float Value(float distance, float radius, float blend) =>
            blend <= 0 ? (distance <= radius ? 1 : 0) : Mathf.Clamp01(1 - (distance - radius) / blend);

        void OnDrawGizmosSelected()
        {
            Gizmos.color = new Color(0.3f, 0.8f, 1f, 0.9f);
            Gizmos.DrawWireSphere(transform.position, radius);
            Gizmos.color = new Color(0.3f, 0.8f, 1f, 0.35f);
            Gizmos.DrawWireSphere(transform.position, radius + Mathf.Max(blend, 0));
        }
    }
}
