import os
from swarm import Swarm

swarm = Swarm(os.environ["SWARM_URL"], os.environ["SWARM_KEY"])
job = swarm.run("pi", {"units": 16, "samples_per_unit": 1_000_000, "seed": 1})
print(job.wait()["pi"])
