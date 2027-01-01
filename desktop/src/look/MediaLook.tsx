import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { api, urlOf } from '../api';
import type { Entry } from '../entry';
import { ExternalIcon } from '../icons';
import { Badge } from '../Tile';
import { LoopIcon, LoudIcon, PauseIcon, PlayIcon, QuietIcon, WholeIcon } from './icons';
import { clockOf, lookOf } from './what';
import './look.css';

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];
/** Seconds that an arrow key goes on or back, and a step of the volume. */
const STEP_S = 5;
const STEP_LOUD = 0.1;
/** The first picture of many videos is black. */
const STILL_AT_S = 0.5;

/** As it was set last, until the app is closed. */
const last = { volume: 1, isMuted: false, speed: 1 };

interface MediaLookProps {
  entry: Entry;
  /** Beside the list: it does not start by itself, and has fewer buttons. */
  isSmall?: boolean;
}

/** A video or a sound. It plays as long as it is shown. */
export function MediaLook({ entry, isSmall = false }: MediaLookProps) {
  const stage = useRef<HTMLDivElement>(null);
  const media = useRef<HTMLVideoElement>(null);
  const isVideo = lookOf(entry) === 'video';
  const url = urlOf(entry);
  const [isPlaying, setIsPlaying] = useState(false);
  const [isBroken, setIsBroken] = useState(false);
  const [isWaiting, setIsWaiting] = useState(true);
  const [time, setTime] = useState(0);
  const [length, setLength] = useState(0);
  const [volume, setVolume] = useState(last.volume);
  const [isMuted, setIsMuted] = useState(last.isMuted);
  const [speed, setSpeed] = useState(last.speed);
  const [isLoop, setIsLoop] = useState(false);
  const [problem, setProblem] = useState('');

  useEffect(() => {
    const element = media.current!;
    setIsBroken(false);
    setIsWaiting(true);
    setTime(0);
    setLength(0);
    element.volume = last.volume;
    element.muted = last.isMuted;
    element.defaultPlaybackRate = last.speed;
    element.preload = isSmall ? 'metadata' : 'auto';
    // The time in the address makes the browser show the picture there.
    element.src = isSmall && isVideo ? `${url}#t=${STILL_AT_S}` : url;
    // It can be that the browser wants a click first.
    if (!isSmall) element.play().catch(() => undefined);
    return () => {
      // Out of the page it would play on, and hold on to the file.
      element.pause();
      element.removeAttribute('src');
      element.load();
    };
  }, [url, isSmall, isVideo]);

  const play = () => {
    const element = media.current!;
    if (!element.paused) return element.pause();
    element.play().catch(() => undefined);
  };
  const seek = (to: number) => {
    const element = media.current!;
    if (!Number.isFinite(element.duration)) return;
    element.currentTime = Math.min(Math.max(to, 0), element.duration);
    setTime(element.currentTime);
  };
  const turnTo = (to: number, muted = false) => {
    const element = media.current!;
    element.volume = Math.min(Math.max(to, 0), 1);
    element.muted = muted;
  };
  const showWhole = () => {
    const change = document.fullscreenElement ? document.exitFullscreen() : stage.current!.requestFullscreen();
    change.catch(() => undefined);
  };
  const openElsewhere = () => void api.openElsewhere(entry.path).catch((cause) => setProblem(String(cause)));

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (isBroken || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    const element = media.current!;
    const isRange = event.target instanceof HTMLInputElement;
    const isChoice = event.target instanceof HTMLSelectElement;
    const { key } = event;
    if (isChoice) return;
    if (key === 'k' || key === 'K') play();
    else if (key === 'm' || key === 'M') turnTo(element.volume, !element.muted);
    else if (key === 'l' || key === 'L') setIsLoop(!isLoop);
    else if ((key === 'f' || key === 'F') && isVideo) showWhole();
    // The space bar closes the quick look. With the video on all of the screen there is none to close.
    else if (key === ' ' && document.fullscreenElement === stage.current && !(event.target instanceof HTMLButtonElement)) play();
    else if (key === 'Home' && !isRange) seek(0);
    else if (key === 'End' && !isRange) seek(element.duration);
    // The volume has the arrow keys for itself.
    else if ((key === 'ArrowLeft' || key === 'ArrowRight') && !(event.target as Element).closest('.media-loud')) seek(element.currentTime + (key === 'ArrowLeft' ? -STEP_S : STEP_S));
    else if (key === 'ArrowUp' || key === 'ArrowDown') turnTo(element.volume + (key === 'ArrowUp' ? STEP_LOUD : -STEP_LOUD));
    else return;
    event.preventDefault();
  };

  const isQuiet = isMuted || volume === 0;
  return (
    <div ref={stage} className="media" data-small={isSmall || undefined} data-kind={isVideo ? 'video' : 'sound'} tabIndex={0} role="group" aria-label={`${isVideo ? 'Video' : 'Sound'}: ${entry.name}`} onKeyDown={onKeyDown}>
      <div className="media-stage" onClick={() => !isBroken && play()} onDoubleClick={() => isVideo && !isBroken && showWhole()}>
        <video
          ref={media}
          className="media-picture"
          hidden={!isVideo || isBroken}
          playsInline
          loop={isLoop}
          onPlay={() => setIsPlaying(true)}
          onPause={() => setIsPlaying(false)}
          onLoadedMetadata={(event) => {
            const element = event.currentTarget;
            setLength(Number.isFinite(element.duration) ? element.duration : 0);
            // Only a sound in the file, or a picture that the browser does not know: then there is nothing to see.
            if (!isVideo || element.videoWidth) return;
            element.pause();
            setIsBroken(true);
          }}
          onDurationChange={(event) => setLength(Number.isFinite(event.currentTarget.duration) ? event.currentTarget.duration : 0)}
          onLoadedData={() => setIsWaiting(false)}
          onWaiting={() => setIsWaiting(true)}
          onPlaying={() => setIsWaiting(false)}
          onTimeUpdate={(event) => setTime(event.currentTarget.currentTime)}
          onVolumeChange={(event) => {
            last.volume = event.currentTarget.volume;
            last.isMuted = event.currentTarget.muted;
            setVolume(last.volume);
            setIsMuted(last.isMuted);
          }}
          onRateChange={(event) => {
            last.speed = event.currentTarget.playbackRate;
            setSpeed(last.speed);
          }}
          onError={(event) => event.currentTarget.hasAttribute('src') && setIsBroken(true)}
        />
        {(!isVideo || isBroken) && (
          <div className="media-sound">
            <Badge name={entry.name} isFolder={false} size="large" />
            {!isSmall && <strong>{entry.name}</strong>}
          </div>
        )}
        {isWaiting && !isBroken && !isSmall && (
          <span className="media-waiting">
            <span className="spinner" role="img" aria-label="Loading" />
          </span>
        )}
      </div>
      {isBroken ? (
        <div className="media-broken" role="alert">
          <span>{problem || `This ${isVideo ? 'video' : 'sound'} is of a kind that cannot be played here. Its usual program may know it.`}</span>
          <button type="button" className="button" onClick={openElsewhere}>
            <ExternalIcon size={16} /> Open with its usual program
          </button>
        </div>
      ) : (
        <div className="media-bar">
          <button type="button" className="tool" title={isPlaying ? 'Pause (K)' : 'Play (K)'} aria-label={isPlaying ? 'Pause' : 'Play'} onClick={play}>
            {isPlaying ? <PauseIcon /> : <PlayIcon />}
          </button>
          <span className="media-time">{clockOf(time)}</span>
          <input
            type="range"
            className="media-seek"
            min={0}
            max={length || 1}
            step="any"
            value={Math.min(time, length || 1)}
            disabled={!length}
            aria-label="Place"
            aria-valuetext={`${clockOf(time)} of ${clockOf(length)}`}
            style={{ backgroundSize: `${length ? (time / length) * 100 : 0}% 100%` }}
            onChange={(event) => seek(Number(event.target.value))}
          />
          <span className="media-time">{clockOf(length)}</span>
          <span className="media-loud">
            <button type="button" className="tool" title={isQuiet ? 'Sound on (M)' : 'Sound off (M)'} aria-label={isQuiet ? 'Sound on' : 'Sound off'} onClick={() => turnTo(volume || 1, !isQuiet)}>
              {isQuiet ? <QuietIcon /> : <LoudIcon />}
            </button>
            {!isSmall && (
              <input
                type="range"
                min={0}
                max={1}
                step={0.05}
                value={isMuted ? 0 : volume}
                aria-label="Volume"
                aria-valuetext={`${Math.round((isMuted ? 0 : volume) * 100)} percent`}
                style={{ backgroundSize: `${(isMuted ? 0 : volume) * 100}% 100%` }}
                onChange={(event) => turnTo(Number(event.target.value))}
              />
            )}
          </span>
          {!isSmall && (
            <>
              <select className="media-speed" title="Speed" aria-label="Speed" value={speed} onChange={(event) => (media.current!.playbackRate = Number(event.target.value))}>
                {SPEEDS.map((one) => (
                  <option key={one} value={one}>
                    {one}×
                  </option>
                ))}
              </select>
              <button type="button" className="tool" title="Again and again (L)" aria-label="Again and again" aria-pressed={isLoop} onClick={() => setIsLoop(!isLoop)}>
                <LoopIcon />
              </button>
            </>
          )}
          {isVideo && (
            <button type="button" className="tool" title="On all of the screen (F)" aria-label="On all of the screen" onClick={showWhole}>
              <WholeIcon />
            </button>
          )}
        </div>
      )}
    </div>
  );
}
