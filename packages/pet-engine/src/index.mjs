/**
 * @fileoverview Public entrypoint for @magpie-deck/pet-engine.
 */

export {
  DEFAULT_PIP_PETPACK,
  loadPetPack,
  validatePetPack,
} from "./pet-pack.mjs";

export {
  BASE_PET_PX,
  BUBBLE_PUSH_PX,
  COMPANION_PET_SCALE,
  MAIN_PET_SCALE,
  MIN_PET_SPACING_PX,
  countBubbleCollisions,
  estimateBubbleSize,
  getPetSizePx,
  resolveStageLayout,
  sampleQuadraticBezier,
} from "./physics.mjs";

export {
  DEFAULT_SOCIAL_COOLDOWN_MS,
  DialogueDirector,
  SOCIAL_SCRIPTS,
  formatPaperPlaneDialogue,
  mapToolToDialogue,
} from "./dialogue-director.mjs";

export {
  HAPPY_CELEBRATE_DURATION_MS,
  MAX_COMPANION_PETS,
  PAPER_PLANE_BUBBLE_DURATION_MS,
  PAPER_PLANE_FLIGHT_DURATION_MS,
  PET_STAGE_STATES,
  PetStageEngine,
  SLEEP_INACTIVITY_MS,
  SOCIAL_ENCOUNTER_DURATION_MS,
  SOCIAL_TRIGGER_DISTANCE_PX,
  TOOL_BUBBLE_DURATION_MS,
} from "./stage-engine.mjs";
