BEGIN;

ALTER TABLE public.game_paths ADD COLUMN IF NOT EXISTS last_synced_id uuid;
ALTER TABLE public.save_versions ADD COLUMN IF NOT EXISTS file_modified_at timestamptz;
ALTER TABLE public.save_versions ADD COLUMN IF NOT EXISTS analysis_data jsonb;
ALTER TABLE public.sync_logs ADD COLUMN IF NOT EXISTS save_version_id uuid
    REFERENCES public.save_versions(id) ON DELETE SET NULL;

LOCK TABLE public.save_versions IN SHARE ROW EXCLUSIVE MODE;

-- Repair duplicate or missing latest flags in databases used by older clients.
WITH ranked AS (
    SELECT id, row_number() OVER (
        PARTITION BY game_id
        ORDER BY is_latest DESC NULLS LAST, created_at DESC NULLS LAST, id DESC
    ) AS rank
    FROM public.save_versions
)
UPDATE public.save_versions AS saves
SET is_latest = ranked.rank = 1
FROM ranked
WHERE saves.id = ranked.id
  AND saves.is_latest IS DISTINCT FROM (ranked.rank = 1);

CREATE UNIQUE INDEX save_versions_one_latest_per_game
    ON public.save_versions (game_id) WHERE is_latest IS TRUE;

CREATE FUNCTION public.record_latest_save_version()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    owner_id uuid;
    next_version integer;
BEGIN
    -- Serialize inserts for a game, including its first upload.
    SELECT user_id INTO owner_id FROM public.games
    WHERE id = NEW.game_id FOR UPDATE;

    IF owner_id IS NULL OR (auth.uid() IS NOT NULL AND (
        owner_id <> auth.uid() OR NOT EXISTS (
            SELECT 1 FROM public.devices
            WHERE id = NEW.device_id AND user_id = owner_id
        )
    )) THEN
        RAISE EXCEPTION 'The game and device must belong to the current user'
            USING ERRCODE = '42501';
    END IF;

    -- Older schemas require a monotonically increasing version number.
    IF pg_catalog.to_jsonb(NEW) ? 'version' THEN
        SELECT COALESCE(MAX((pg_catalog.to_jsonb(saves)->>'version')::integer), 0) + 1
        INTO next_version FROM public.save_versions AS saves WHERE game_id = NEW.game_id;
        NEW := pg_catalog.jsonb_populate_record(NEW, pg_catalog.jsonb_build_object('version', next_version));
    END IF;

    IF NEW.is_latest IS TRUE THEN
        UPDATE public.save_versions SET is_latest = false
        WHERE game_id = NEW.game_id AND is_latest IS TRUE;
    END IF;
    RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION public.record_latest_save_version() FROM PUBLIC;
CREATE TRIGGER record_latest_save_version
    BEFORE INSERT ON public.save_versions
    FOR EACH ROW EXECUTE FUNCTION public.record_latest_save_version();

COMMIT;
