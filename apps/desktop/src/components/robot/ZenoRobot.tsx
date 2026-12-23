// The ZENO Ivory robot: a still portrait; only the rings inside the chest core
// turn. The rotor is the supplied 6 s loop (360 frames at 60 fps), played by
// the browser's video pipeline, so nothing re-renders while it runs. Helmet,
// body, housing and the glowing centre never move. Hidden windows and reduced
// motion pause it; if playback fails, the still underneath stays visible.
import { memo, useEffect, useRef } from "react";
import portrait from "./zeno-ivory.png";
import rotor from "./zeno-rotor.mp4";
import "./ZenoRobot.css";

export const ZenoRobot = memo(function ZenoRobot({ active = true }: { active?: boolean }) {
  const video = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    const el = video.current;
    if (!el) return;
    const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
    let live = true;
    let turn = 0;
    const still = () => delete el.dataset.playing;
    const sync = () => {
      const id = ++turn;
      if (!active || motion.matches || document.hidden) {
        el.pause();
        still();
        return;
      }
      el.muted = true;
      Promise.resolve(el.play())
        .then(() => {
          if (live && id === turn && !el.paused) el.dataset.playing = "true";
        })
        .catch(() => {
          if (live && id === turn) still();
        });
    };
    el.addEventListener("error", still);
    document.addEventListener("visibilitychange", sync);
    motion.addEventListener("change", sync);
    sync();
    return () => {
      live = false;
      el.removeEventListener("error", still);
      document.removeEventListener("visibilitychange", sync);
      motion.removeEventListener("change", sync);
      el.pause();
      still();
    };
  }, [active]);

  return (
    <div className="zeno-ivory" aria-hidden>
      <img className="zeno-ivory__body" src={portrait} alt="" draggable={false} decoding="async" />
      <video ref={video} className="zeno-ivory__rotor" src={rotor} muted loop playsInline disablePictureInPicture preload="auto" tabIndex={-1} />
    </div>
  );
});
