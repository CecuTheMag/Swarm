-- Spec 0038: finished jobs their network put away. They keep their results and are left
-- out of the lists.
ALTER TABLE jobs ADD COLUMN hidden_at timestamptz;
