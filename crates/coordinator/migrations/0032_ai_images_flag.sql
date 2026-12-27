-- Pictures have a switch of their own (spec 0028): whether they stay is decided apart from
-- the other AI jobs. On, as before.
INSERT INTO feature_flags (key, enabled, description) VALUES
    ('ai_images', true, 'Задачи „Картини с ИИ“: картини, рисувани от мрежата');
