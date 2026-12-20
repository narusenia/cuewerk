// Hears for positioned sounds.
using UnityEngine;

namespace Cuewerk
{
    /// <summary>Hears for positioned sounds (<see cref="CuewerkSpeaker"/>): put it on the camera or the player.</summary>
    [Icon("Packages/com.cuewerk.cuewerk/Editor/Icons/CuewerkListener.png")]
    [AddComponentMenu("Cuewerk/Cuewerk Listener")]
    public sealed class CuewerkListener : MonoBehaviour
    {
        void LateUpdate() => CuewerkAudio.Instance.SetListener(transform.position, transform.right);
    }
}
