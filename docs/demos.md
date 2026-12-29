# Demos

<!-- Made by scripts/demos-doc.py from the files in demos/. -->

124 ready scenes, one picture each. Click a picture for its commands.

- In the window: **Demos**, beside the File menu. The console says what to see, why it is so, and
  what to try; **Next** and **Back** walk through all of them, **End demos** brings back what was open before.
- In the console: `demo` lists them, `demo NAME` opens one, `demo next`, `demo random`, `demo commands`, `demo end`.
- From the start: `wavelab-solver --demo NAME`.

[Smith chart](#smith-chart) (15) · [Waves in media](#waves-in-media) (14) · [Transmission line](#transmission-line) (18) · [Antennas](#antennas) (21) · [Field 3-D](#field-3-d) (17) · [Ultrasound](#ultrasound) (26) · [Acoustics](#acoustics) (13)

## Smith chart

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/broken-cable-looks-matched.txt"><img src="img/demos/smith-broken-cable-looks-matched.png" alt="The antenna is gone, the SWR good"></a><br>
<b>The antenna is gone, the SWR good</b><br>
The orange point on the rim is the end of a cable whose antenna has broken off: SWR ∞. The yellow spiral follows 5 λ of cable from there toward the transmitter, with 10 dB of loss, and turns 10 times. It ends at the blue point, SWR 1.22.<br>
<b>Why</b> Nothing takes power at the broken end, so the whole wave comes back: |Γ| = 1, where Γ is reflected over arriving voltage. The meter sees this echo after two trips through the cable, 10 dB weaker each time: |Γ| = 10^(−20 / 20) = 0.1. The SWR, highest over lowest voltage on the line, is (1 + |Γ|) / (1 − |Γ|) = 1.22. So a good SWR at the transmitter says little about an antenna behind a long cable. Measure at the antenna, or know the loss.<br>
<b>Try</b> <code>set construction.loss_db 20</code> shrinks the spiral to |Γ| = 0.01, SWR 1.02, inside the blue circle of the 10 dB cable.<br>
<code>demo broken-cable-looks-matched</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/cable-curls-the-curve.txt"><img src="img/demos/smith-cable-curls-the-curve.png" alt="Three metres of cable curl the curve"></a><br>
<b>Three metres of cable curl the curve</b><br>
Grey is the impedance of a dipole for 146 MHz, from 130 to 162 MHz. Blue is the same antenna measured through 3 m of 50 Ω cable: the open curve has become a curl, with a small loop at 146 MHz.<br>
<b>Why</b> A cable of length ℓ turns each point clockwise round the centre by 720° · ℓ / λ, a full turn for half a wavelength. The wave in this cable runs at 0.66 c (its velocity factor), so 3 m are 1.97 λ at 130 MHz and 2.46 λ at 162 MHz: 0.49 λ more, almost a whole turn between the ends of the band. An analyser at the transmitter's end shows the blue curve. Take the cable out of the measurement before you trim the antenna.<br>
<b>Try</b> <code>set selected 25</code> draws the circle of the blue bead at 138 MHz, and the grey one of 138 MHz lies on it too: a cable without loss turns every point but changes no SWR.<br>
<code>demo cable-curls-the-curve</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/dipole-sweep.txt"><img src="img/demos/smith-dipole-sweep.png" alt="A dipole swept through its resonance"></a><br>
<b>A dipole swept through its resonance</b><br>
Each bead is the impedance of a 97.7 cm dipole of 6 mm wire, one every 2 MHz from 130 to 162 MHz. The curve rises from the lower half of the chart to the upper and crosses the axis at 146 MHz, at 63 Ω. The dashed circle is SWR 2 on 50 Ω: the beads from 139.4 to 152.4 MHz are inside.<br>
<b>Why</b> Below 146 MHz the antenna acts like a capacitor (reactance X &lt; 0, lower half), above like a coil (X &gt; 0, upper half). At resonance X = 0, and what is left is the resistance that stands for the radiated power. This happens a little below half a wavelength, c / (2f) = 102.7 cm, because the field at the ends makes the wire act longer: 97.7 cm are 95 % of it. The circle shows the band that a 50 Ω transmitter can use.<br>
<b>Try</b> <code>set z0 75</code> moves the curve to the left, because its points are loads in ohms, and the band grows to 138.7–155.3 MHz.<br>
<code>demo dipole-sweep</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/double-stub-blind-spot.txt"><img src="img/demos/smith-double-stub-blind-spot.png" alt="The blind spot of a double stub"></a><br>
<b>The blind spot of a double stub</b><br>
Two shorted stubs match 12.5 − j37.5 Ω. Blue: stub 1 moves the load to the grey ring. Yellow: λ/8 of line turns it onto the circle g = 1. Green: stub 2 takes it to the centre. The grey ring never enters the red field, g &gt; 2.<br>
<b>Why</b> A stub is a short piece of line beside the main one. It changes only b in the admittance y = g + jb. The grey ring holds all points that the line between the stubs turns onto g = 1. Its largest g is 1 / sin²(360° · d / λ), 2 for d = λ/8. Here y goes from 0.4 + j1.2 to 0.4 + j0.2, 1 + j1 and 1. More than g = 2 needs another spacing.<br>
<b>Try</b> <code>set points.159.impedance [15, 10]</code> puts the load into the red field, at g = 2.31, where stub 1 can only push it round inside.<br>
<code>demo double-stub-blind-spot</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/four-parts-four-ways.txt"><img src="img/demos/smith-four-parts-four-ways.png" alt="Four parts, four ways to move"></a><br>
<b>Four parts, four ways to move</b><br>
Four ways lead away from 25 + j25 Ω, one for each part. In series, 25 Ω each: a coil (blue) and a capacitor (pink). In parallel, 50 Ω each: a capacitor (green) and a coil (yellow). Green ends in the centre, at 50 Ω.<br>
<b>Why</b> A part in series adds reactance and leaves R alone, so the point stays on its circle of constant r = R / Z₀. In parallel the admittances y = 1 / z = g + jb add up: g stays, and the point runs along a circle of constant g. Here y = 1 − j1, the capacitor adds +j1, and y = 1 is a match with a single part. A coil in series and a capacitor in parallel go clockwise, the two others go back.<br>
<b>Try</b> <code>set show.impedance_grid off</code> leaves the orange admittance grid, where both parallel parts run on one circle, g = 1.<br>
<code>demo four-parts-four-ways</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/l-match.txt"><img src="img/demos/smith-l-match.png" alt="Two parts match 10 Ω to 50"></a><br>
<b>Two parts match 10 Ω to 50</b><br>
Two ways from 10 Ω, left, to 50 Ω, the centre, at 2.4 GHz. Over the top: a coil in series (blue), then a capacitor in parallel (green). Underneath: a capacitor in series (pink), then a coil in parallel (yellow).<br>
<b>Why</b> The series part moves the point along r = 10 / 50 = 0.2 to the circle g = 1. From there a part in parallel ends at 50 Ω, because it changes only b in the admittance 1 / z = g + jb. The series part needs √(R₁ · (R₂ − R₁)) = √(10 · 40) = 20 Ω, the other one R₁ · R₂ / 20 Ω = 25 Ω. The upper way holds back harmonics (a low-pass), the lower one blocks direct current (a high-pass).<br>
<b>Try</b> <code>set construction.kind quarter-wave</code> shows the way without parts, one λ/4 section of line with 22.36 Ω.<br>
<code>demo l-match</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/loop-widens-band.txt"><img src="img/demos/smith-loop-widens-band.png" alt="A loop widens the antenna&#x27;s band"></a><br>
<b>A loop widens the antenna's band</b><br>
Red is an antenna of 30 Ω at 2.45 GHz, one bead every 10 MHz; it stays inside the dashed circle, SWR 2, for 153 MHz. Green is the same antenna with 7.5 pF and 0.563 nH in parallel: its curve ties a loop inside the circle and stays there for 370 MHz.<br>
<b>Why</b> The antenna is a series resonance. Its Q = 10 says how sharp it is: off resonance the reactance is X = R · Q · (f / f₀ − f₀ / f). The added pair resonates at the same frequency, 1 / (2π√(LC)) = 2.45 GHz, but in parallel, which turns the sign round: above f₀ the antenna is a coil and the pair a capacitor. They cancel in part, and the curve turns back. A second resonance often widens the band of a small antenna.<br>
<b>Try</b> <code>set z0 35</code> matches the middle of the band better, SWR 1.17 instead of 1.67, but the band shrinks to 278 MHz: the widest band wants a mismatch in the middle.<br>
<code>demo loop-widens-band</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/quarter-wave-two-places.txt"><img src="img/demos/smith-quarter-wave-two-places.png" alt="Two places for a quarter-wave section"></a><br>
<b>Two places for a quarter-wave section</b><br>
Yellow is the way along a 50 Ω line, away from 30 + j40 Ω. It crosses the axis at 150 Ω after λ/8 and at 16.7 Ω after 3λ/8. From there a λ/4 section of 86.6 Ω (blue) or 28.9 Ω (green) leads to 50 Ω.<br>
<b>Why</b> A λ/4 section of line with the characteristic impedance Z₁ turns a resistance R into Z₁² / R. For 50 Ω it needs Z₁ = √(50 · R): √(50 · 150) = 86.6 Ω or √(50 · 16.7) = 28.9 Ω. R must be a pure resistance, so the 50 Ω line first carries the point to the axis. The arcs of the sections are not centred on the chart, because their impedance is not 50 Ω. On a board, take the one whose width you can make.<br>
<b>Try</b> <code>set construction.kind quarter-wave</code> lets the app work out the first way: z = 3.00, section 86.60 Ω.<br>
<code>demo quarter-wave-two-places</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/short-becomes-open.txt"><img src="img/demos/smith-short-becomes-open.png" alt="A quarter wave turns short into open"></a><br>
<b>A quarter wave turns short into open</b><br>
Follow the yellow arc from the short, left, toward the generator: j20.7 Ω after λ/16, j50 Ω at the top after λ/8, j121 Ω after 3λ/16, and an open circuit after λ/4, right.<br>
<b>Why</b> Half a wavelength of line is a full turn on the chart, so a quarter is half a turn, from Z = 0 to Z = ∞. On the way a line of length ℓ shows Z = j · 50 Ω · tan(360° · ℓ / λ). That is a reactance, as from a coil: a short takes no power, so the point stays on the rim. Boards for high frequencies use pieces of line as coils, and shorted λ/4 pieces to ground a trace unnoticed by the signal.<br>
<b>Try</b> <code>set construction.distance_wl 0.375</code> goes past the open end, where the same short is a capacitor of −j50 Ω (z = −j1).<br>
<code>demo short-becomes-open</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/six-loads-one-swr.txt"><img src="img/demos/smith-six-loads-one-swr.png" alt="Six loads, one SWR"></a><br>
<b>Six loads, one SWR</b><br>
Six different loads lie on one dashed circle round the centre, SWR 2: 25 Ω, 100 Ω and four loads with a reactance.<br>
<b>Why</b> The distance of a point from the centre is |Γ|, and Γ = (Z − Z₀) / (Z + Z₀) is reflected over arriving voltage. For 100 Ω on 50 Ω it is 50 / 150 = 1/3; the others have the same size at other angles. The SWR, highest over lowest voltage on the line, is (1 + |Γ|) / (1 − |Γ|) = 2 for all six. To match a load you need the angle too: a network analyser measures it, an SWR meter does not.<br>
<b>Try</b> <code>set z0 75</code> spreads the same six loads from SWR 1.33 (100 Ω) to SWR 3 (25 Ω).<br>
<code>demo six-loads-one-swr</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/slotted-line-load.txt"><img src="img/demos/smith-slotted-line-load.png" alt="Find the load from a voltage minimum"></a><br>
<b>Find the load from a voltage minimum</b><br>
The blue point is a voltage minimum, measured 0.15 λ from the load on a 50 Ω line with SWR 3; there z = 0.333. The arc runs 0.15 λ toward the load, counterclockwise, and ends at the load, 39.9 − j50.5 Ω.<br>
<b>Why</b> At a voltage minimum the reflected wave is exactly opposite to the arriving one. The impedance there is real and the lowest on the line: z = Z / Z₀ = 1 / SWR, with SWR = highest over lowest voltage. For SWR 3 that is 16.7 Ω. The load lies 0.15 λ farther on, 720° · 0.15 = 108° on the chart. A voltage probe and a ruler are enough to find a complex impedance, which is how it was done before network analysers.<br>
<b>Try</b> <code>set construction.distance_wl 0.15</code> goes the wrong way round, the usual mistake: +j1.01 instead of −j1.01, a coil instead of a capacitor.<br>
<code>demo slotted-line-load</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/stub-bandwidth.txt"><img src="img/demos/smith-stub-bandwidth.png" alt="Two stub matches, two bandwidths"></a><br>
<b>Two stub matches, two bandwidths</b><br>
Two ways to match 100 + j50 Ω with a stub, one bead per 2.5 % of frequency from 0.85 to 1.15 f₀. Both pass the centre at f₀. Green (stub λ/8 long, 0.199 λ from the load) stays under SWR 2 from 0.84 to 1.24 f₀, red (stub 3λ/8 long, 0.375 λ from the load) only from 0.89 to 1.07 f₀.<br>
<b>Why</b> A stub is a piece of line beside the main one, here shorted at its end. All lengths are fixed in metres, so in wavelengths they grow with frequency, and a line turns the point by 720° · ℓ / λ. With 10 % more frequency, 0.199 λ turn it 14° too far and 0.375 λ turn it 27° too far, and the long stub drifts three times as fast as the short one. Of several solutions, the one with the least line has the widest band.<br>
<b>Try</b> <code>set compass_circles [0.2]</code> draws SWR 1.5, where the green match still holds over 22 % of the frequency and the red one over 10 %.<br>
<code>demo stub-bandwidth</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/transducer-loop.txt"><img src="img/demos/smith-transducer-loop.png" alt="A 40 kHz transducer draws a loop"></a><br>
<b>A 40 kHz transducer draws a loop</b><br>
Model of an ultrasonic speaker on a 500 Ω chart, one bead every 100 Hz from 38 to 43 kHz. Red is the speaker alone, 458 − j138 Ω at 40 kHz. Green has a coil of 6.6 mH in parallel: its loop lies evenly about the axis, and 40 kHz is in the centre.<br>
<b>Why</b> The moving part acts like 500 Ω, 86 mH and 0.184 nF in series, resonant at 40 kHz. The electrodes add a capacitor of 2.4 nF beside it, −1 / (2πfC) = −1658 Ω at 40 kHz, which pulls the red loop down. A coil with the same reactance in parallel, L = 1 / ((2πf)² · C) = 6.6 mH, supplies the capacitor's current, and only the 500 Ω remain. The amplifier then gives only the current that does work.<br>
<b>Try</b> <code>set z0 50</code> shows why 50 Ω equipment is no use here: both loops hang at the open end, and even with the coil the SWR at 40 kHz is 10.<br>
<code>demo transducer-loop</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/two-quarter-waves.txt"><img src="img/demos/smith-two-quarter-waves.png" alt="Two quarter waves beat one"></a><br>
<b>Two quarter waves beat one</b><br>
200 Ω matched to 50 Ω in two ways, one bead per 2.5 % of frequency from 0.6 to 1.4 f₀. Red, one λ/4 section of 100 Ω, runs straight through the centre. Green, two sections of 141.4 and 70.7 Ω, stops there and turns. The dashed circle is SWR 1.5.<br>
<b>Why</b> A λ/4 section of Z₁ turns a resistance R into Z₁² / R. One section needs √(200 · 50) = 100 Ω. Two go by way of 141.4² / 200 = 100 Ω to 70.7² / 100 = 50 Ω. Both are exact only at f₀. With two, each step is smaller, and close to f₀ their reflections cancel. The SWR stays under 1.5 over 35 % of the frequency with one section and over 70 % with two: more length buys more bandwidth.<br>
<b>Try</b> <code>set compass_circles [0.0909]</code> draws SWR 1.2, and there it is 45 % against 16 %.<br>
<code>demo two-quarter-waves</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/wrong-cable-circle.txt"><img src="img/demos/smith-wrong-cable-circle.png" alt="The wrong cable turns 50 into 112"></a><br>
<b>The wrong cable turns 50 into 112</b><br>
A 50 Ω load behind 75 Ω TV cable of growing length, on a 50 Ω chart. The beads leave the centre, reach 112.5 Ω after λ/4, on the dashed circle SWR 2.25, and are back at 50 Ω after λ/2.<br>
<b>Why</b> The load does not fit the cable: Γ = (50 − 75) / (50 + 75) = −0.2, reflected over arriving voltage. On the cable the point runs round 75 Ω; a 50 Ω meter measures against 50 Ω and sees a circle beside its centre. After λ/4 it reads 75² / 50 = 112.5 Ω, SWR 2.25. On a cable with the right Z₀ and little loss the SWR is the same at every length. If yours changes when you add cable, cable and meter have different Z₀.<br>
<b>Try</b> <code>set z0 75</code> puts the circle round the centre, because on the cable itself the SWR is 1.5 everywhere.<br>
<code>demo wrong-cable-circle</code>
</td>
</tr>
</table>

## Waves in media

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/copper-crawl.txt"><img src="img/demos/waves-copper-crawl.png" alt="In copper a 60 Hz wave jogs"></a><br>
<b>In copper a 60 Hz wave jogs</b><br>
One wavelength inside copper at 60 Hz, with E in blue and H in orange. The white bar marks λ = 53.6 mm, the dashed yellow line the skin depth δ = 8.5 mm. The readout gives the speed, v_p = 3.2 m/s.<br>
<b>Why</b> In copper the conduction current σE is 10¹⁶ times the displacement current ωεE. In such a good conductor the wave loses height as fast as it turns its phase: α = β = 1/δ, with the skin depth δ = √(2 / (ωμσ)) = 8.5 mm. So λ = 2πδ = 53.6 mm, against 5000 km in air, and the speed λf is 3.2 m/s, the pace of a jogger. In practice the middle of a thick busbar carries little current.<br>
<b>Try</b> <code>set frequency 6kHz</code>: 100 times the frequency gives 10 times the speed, 32 m/s, and a tenth of the depth, 0.85 mm.<br>
<code>demo copper-crawl</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/fr4-backplane.txt"><img src="img/demos/waves-fr4-backplane.png" alt="20 inches of FR-4 at 10 GHz"></a><br>
<b>20 inches of FR-4 at 10 GHz</b><br>
20 inches (508 mm) of FR-4 board at 10 GHz, which is 35 wavelengths. The blue wave shrinks to 11 % of its height; the grey dashed wave is the same one without loss.<br>
<b>Why</b> The loss tangent tan δ = σ / (ωε) compares the part of the current that heats the board with the part that only stores energy. FR-4 has 0.02. The wave falls as e^(−αz), and for a small loss α = (π / λ) tan δ. That is only 0.55 dB per wavelength, but 35 wavelengths add up to 19 dB: 1.2 % of the power arrives. The loss in the copper of the trace comes on top and is not in this picture.<br>
<b>Try</b> <code>set medium.eps_r 3.66</code> and then <code>set medium.conductivity 0.00753</code>: a laminate made for radio frequencies, with tan δ = 0.0037, loses 6.4 dB per metre instead of 37.7.<br>
<code>demo fr4-backplane</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/ground-radar.txt"><img src="img/demos/waves-ground-radar.png" alt="Ground radar: a pulse 1.15 m down"></a><br>
<b>Ground radar: a pulse 1.15 m down</b><br>
A 400 MHz burst runs down into damp soil. At the start it is 1.15 m deep and has 49 % of its height left. The grey dashed burst is the same one without loss.<br>
<b>Why</b> A wave in a material travels at v = c / √εr. Here √9 = 3, so v = c/3 and each metre takes 10 ns: a radar turns the time of an echo into a depth in this way. The soil also conducts, and the height falls as e^(−z/δ) with the skin depth δ = 1.6 m. That leaves 49 % at 1.15 m, and 24 % for an echo back at the surface, even if everything were reflected.<br>
<b>Try</b> <code>set medium.conductivity 0.1</code>: in wet clay δ falls from 1.6 m to 16 cm. Each metre costs 53 dB, on the way down and again on the way up, and the radar sees nothing.<br>
<code>demo ground-radar</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/induction-hob.txt"><img src="img/demos/waves-induction-hob.png" alt="Why an induction hob wants steel"></a><br>
<b>Why an induction hob wants steel</b><br>
The field of a 25 kHz hob goes into the steel of a pan, with E in blue and H in orange. After 0.25 mm 37 % of it is left, after 1 mm 2 %. The readout gives η = 3.51 mΩ, with H 45° behind E.<br>
<b>Why</b> The coil sets H at the surface of the pan, and H drives a current in a layer about one skin depth thick, δ = √(2 / (ωμσ)). For a given H the heat goes with the surface resistance R = 1 / (σδ), which is |η| / √2. Steel is magnetic, μr = 100, so δ is only 0.25 mm and R is 2.5 mΩ. Copper has 0.041 mΩ. The same coil current therefore makes 60 times less heat in a copper pan.<br>
<b>Try</b> <code>set medium.mu_r 1</code> and then <code>set medium.conductivity 5.8e7</code>: the copper pan. δ is not much larger, 0.42 mm, but η drops to 58 µΩ, and the heat with it.<br>
<code>demo induction-hob</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/invisible-wall.txt"><img src="img/demos/waves-invisible-wall.png" alt="A wall that no wave can see"></a><br>
<b>A wall that no wave can see</b><br>
A wave in air (left) meets a wall with εr = 4 and μr = 4 (right). Inside the wall it is four times shorter, yet the reflected wave, the pink dashed line, stays at zero.<br>
<b>Why</b> A wave is reflected where the impedance η = √(μ/ε), the ratio of E to H, changes: Γ = (η₂ − η₁) / (η₂ + η₁). In this wall μ and ε are both four times larger, so η₂ is still 377 Ω and Γ = 0. The speed c / √(μr εr) falls to c/4, and the wavelength with it, but that alone reflects nothing. Ordinary walls have μr = 1, so for them a slower wave always means a reflection too.<br>
<b>Try</b> <code>set medium.mu_r 1</code>: now it is plain glass. η₂ halves to 188 Ω, 11 % of the power comes back, and the SWR in front of the wall, the highest |E| over the lowest, is 2.<br>
<code>demo invisible-wall</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/microwave-steak.txt"><img src="img/demos/waves-microwave-steak.png" alt="The middle of the steak stays cold"></a><br>
<b>The middle of the steak stays cold</b><br>
A 2.45 GHz wave goes into muscle. At the dashed yellow line, 22 mm deep, E is down to 37 %. The yellow curve below is the power: half of it is gone after 7.7 mm.<br>
<b>Why</b> What the wave loses becomes heat on the spot. Water and salt in the muscle take the energy; together they count as a conductivity σ = 1.74 S/m. E falls as e^(−z/δ) with the skin depth δ = 22 mm. Power goes as E², so it falls twice as fast, as e^(−2z/δ), and is halved after 0.35 δ = 7.7 mm. The middle of a thick steak gets almost nothing and has to wait for heat from outside.<br>
<b>Try</b> <code>set medium.eps_r 3.2</code> and then <code>set medium.conductivity 0.0004</code>: the steak is frozen. δ is now 24 m, so ice hardly heats, while a spot that has thawed does. That is why defrosting takes breaks.<br>
<code>demo microwave-steak</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/mystery-wall.txt"><img src="img/demos/waves-mystery-wall.png" alt="SWR 3 tells what the wall is"></a><br>
<b>SWR 3 tells what the wall is</b><br>
In the air (left) the grey envelope of E goes from 0.5 to 1.5, and its minimum is right at the wall. The incident wave is green, the reflected one pink.<br>
<b>Why</b> This is an exam problem solved backwards. The standing-wave ratio, highest over lowest |E|, is SWR = (1 + |Γ|) / (1 − |Γ|). SWR 3 gives |Γ| = 1/2, so a quarter of the power is reflected. A minimum at the wall means that the reflected wave starts inverted, Γ = −1/2. From Γ = (η₂ − η₁) / (η₂ + η₁) follows η₂ = η₁/3, and with μr = 1 the impedance goes as 1/√εr, so εr = 9.<br>
<b>Try</b> <code>set medium.eps_r 1</code> and then <code>set medium.mu_r 9</code>: SWR 3 again, but with the maximum at the wall, Γ = +1/2. The SWR alone does not tell the two walls apart.<br>
<code>demo mystery-wall</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/one-ounce-copper.txt"><img src="img/demos/waves-one-ounce-copper.png" alt="1 oz copper is one skin deep"></a><br>
<b>1 oz copper is one skin deep</b><br>
The plot is 70 µm wide, as thick as 2 oz copper. At 3.57 MHz the dashed yellow line, the skin depth, is at 35 µm. At the right edge 13.5 % of the field is left.<br>
<b>Why</b> At high frequency the field, and the current with it, falls to 37 % within one skin depth, δ = √(2 / (ωμσ)). 1 oz copper, one ounce per square foot, is 35 µm thick, and δ has this value at 3.57 MHz. A second ounce would carry little more. So below this frequency thicker copper lowers the resistance of a trace. Above it a wider trace helps, a thicker one hardly.<br>
<b>Try</b> <code>set frequency 57MHz</code> and then <code>set window_wl 1.273</code>: 16 times the frequency and a quarter of the depth, 8.8 µm. At 35 µm, behind the first ounce, only 2 % of the field is left.<br>
<code>demo one-ounce-copper</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/out-of-water.txt"><img src="img/demos/waves-out-of-water.png" alt="More field outside, yet less power"></a><br>
<b>More field outside, yet less power</b><br>
A wave comes out of water (left, εr = 80) into air (right). At the surface E swings to 1.80 times the incoming field and H (orange) to 0.20 times. The yellow line below shows that 36 % of the power gets out.<br>
<b>Why</b> E and H have the same value on both sides of the surface, but their ratio η must change from 42 Ω in water, 377 Ω / √80, to 377 Ω in air. So E grows, by τ = 2η₂ / (η₂ + η₁) = 1.80, and H shrinks to 0.20. Power is the product of the two: 1.80 × 0.20 = 36 %. The other 64 % goes back into the water. A larger E is not more power when H is small.<br>
<b>Try</b> <code>set medium_1.eps_r 1</code> and then <code>set medium.eps_r 80</code>: the way round is turned, from air into water. The same 36 % crosses, but now E falls to 0.20 and has its minimum at the surface.<br>
<code>demo out-of-water</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/silicon-loss-tangent.txt"><img src="img/demos/waves-silicon-loss-tangent.png" alt="Silicon between metal and insulator"></a><br>
<b>Silicon between metal and insulator</b><br>
Silicon of 10 Ω·cm at 15.4 GHz. E (blue) falls to 37 % within 2.0 mm, well before one wavelength of 5.2 mm is over, and H (orange) is 22.5° behind E.<br>
<b>Why</b> Two currents flow in silicon: the conduction current σE, which heats it, and the displacement current ωεE, which stores energy. Their ratio σ / (ωε) is far above 1 in a metal and far below 1 in an insulator. It falls as the frequency rises, and with σ = 10 S/m and εr = 11.7 it is 1 at 15.4 GHz. At this point every material loses 22.6 dB per wavelength. The silicon under a chip is a poor metal at lower frequencies and a lossy insulator at higher ones.<br>
<b>Try</b> <code>set frequency 1GHz</code>: nearly a metal, σ/ωε = 15. <code>set frequency 100GHz</code>: an insulator with some loss, 0.15.<br>
<code>demo silicon-loss-tangent</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/skin-60ghz.txt"><img src="img/demos/waves-skin-60ghz.png" alt="60 GHz stops in your skin"></a><br>
<b>60 GHz stops in your skin</b><br>
A 60 GHz wave comes from the air (left) onto skin (right). 38 % of the power goes back. What gets in falls to 37 % of its height at the dashed line, 0.48 mm deep, and is almost gone at 1.5 mm.<br>
<b>Why</b> Skin is wet: at 60 GHz it has εr = 7.98 and σ = 36.4 S/m. Its impedance is about 102 Ω, against 377 Ω in air, so Γ = (η₂ − η₁) / (η₂ + η₁) has the size 0.61, and |Γ|² = 38 % of the power is reflected. The rest falls as e^(−2z/δ), with the skin depth δ = 0.48 mm: after 1.1 mm 99 % of it is heat. So a hand in the way ends a 60 GHz link.<br>
<b>Try</b> <code>set frequency 28GHz</code>, <code>set medium.eps_r 16.55</code> and <code>set medium.conductivity 25.8</code>: the same skin at 28 GHz. The wave goes twice as deep, δ = 0.92 mm, which is still only skin.<br>
<code>demo skin-60ghz</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/speed-of-light-kitchen.txt"><img src="img/demos/waves-speed-of-light-kitchen.png" alt="Measure c with a chocolate bar"></a><br>
<b>Measure c with a chocolate bar</b><br>
A 2.45 GHz wave in front of the metal wall of an oven (right). E (blue) is zero at the wall and every 61.2 mm before it; H (orange) is largest at the same places.<br>
<b>Why</b> Metal allows almost no E at its surface, so the reflected wave starts inverted, Γ = −1. Together the two waves stand still, with a zero of E every λ/2 = 61.2 mm. A chocolate bar that does not turn melts between the zeros. The distance d of two soft spots and the frequency on the oven's label give c = 2 d f = 2 × 61.2 mm × 2.45 GHz = 3.00 × 10⁸ m/s. Real ovens have six walls, so the answer is rougher.<br>
<b>Try</b> <code>set medium.conductivity 0</code> and then <code>set medium.eps_r 9</code>: a wall of glass. The minima stay in place, but there E only falls to half of the incoming wave.<br>
<code>demo speed-of-light-kitchen</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/submarine.txt"><img src="img/demos/waves-submarine.png" alt="Radio for a submarine: 20 kHz"></a><br>
<b>Radio for a submarine: 20 kHz</b><br>
20 kHz comes from the air (left, axis in km) into the sea (right, axis in m). H (orange) goes into the water and is down to 37 % at 1.8 m. E (blue) is almost zero there.<br>
<b>Why</b> Sea water conducts, σ = 4 S/m, and its impedance at 20 kHz is only 0.2 Ω against 377 Ω in air. So all but 0.15 % of the power is reflected, and what enters has almost no E. The skin depth δ = √(2 / (ωμσ)) is 1.8 m, a loss of 4.9 dB per metre. It grows as 1/√f, so a low frequency reaches deeper. Stations for submarines work near 20 kHz for this reason, the largest with a megawatt or more.<br>
<b>Try</b> <code>set frequency 1MHz</code>: δ shrinks from 1.8 m to 0.25 m. A metre of water now costs 34.5 dB, so no submarine hears AM radio.<br>
<code>demo submarine</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/wifi-through-concrete.txt"><img src="img/demos/waves-wifi-through-concrete.png" alt="Wi-Fi meets 20 cm of concrete"></a><br>
<b>Wi-Fi meets 20 cm of concrete</b><br>
5.5 GHz goes from the air (left) into concrete (right). The picture ends 20 cm inside. 84.5 % of the power crosses the surface, and at the right edge 0.3 % of that is left.<br>
<b>Why</b> A wall weakens a wave in two ways. At the surface a part is reflected, |Γ|² = 15.5 %, which costs only 0.7 dB. Inside, the power falls as e^(−2z/δ), and with the skin depth δ = 69 mm that is 125 dB per metre, or 25 dB for 20 cm. In a thick wall the way through decides. Concrete conducts better at higher frequencies, so a wall takes more from the 5 GHz band than from the 2.4 GHz band.<br>
<b>Try</b> <code>set frequency 2.45GHz</code> and then <code>set medium.conductivity 0.093</code>: the older band. It loses 66 dB per metre, only 13 dB for the same 20 cm. The picture now ends at 45 cm.<br>
<code>demo wifi-through-concrete</code>
</td>
</tr>
</table>

## Transmission line

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/capacitor-longer-line.txt"><img src="img/demos/line-capacitor-longer-line.png" alt="A capacitor makes the line look longer"></a><br>
<b>A capacitor makes the line look longer</b><br>
The load is a capacitor of −j50 Ω. The voltage goes down to zero 0.125 λ from the end, where the probe stands, and not at 0.25 λ as on an open line.<br>
<b>Why</b> A capacitor takes no power, so it sends the whole wave back, as an open end does, only with another phase. An open line of length ℓ shows Z = −j · 50 Ω / tan(360° · ℓ / λ), which is −j50 Ω for ℓ = λ/8. The wave cannot tell the capacitor from another λ/8 of open line, and the whole pattern moves by λ/8. For the same reason a metal plate on top of a short antenna replaces a piece of its wire.<br>
<b>Try</b> <code>set load_x 50</code> puts a coil there and the first minimum at 0.375 λ, as if the line went on for λ/8 to a short.<br>
<code>demo capacitor-longer-line</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/end-resistor.txt"><img src="img/demos/line-end-resistor.png" alt="End resistor: clean everywhere, but 51 mA"></a><br>
<b>End resistor: clean everywhere, but 51 mA</b><br>
A driver of 15 Ω sends a 3.3 V step into a 50 Ω line with 50 Ω at its end. One edge of 2.54 V runs along the line and no echo comes back: probe (yellow) and load end (dashed) each see one clean step. The current stays at 50.8 mA.<br>
<b>Why</b> The end reflects ΓL = (R_L − Z₀) / (R_L + Z₀) of the arriving voltage, and that is 0 when R_L = Z₀. Every gate along the line sees a single edge, which suits a bus with many receivers. But driver and resistor share the voltage for as long as the output is high: 3.3 V · 50 / 65 = 2.54 V and 3.3 V / 65 Ω = 50.8 mA. That is 129 mW of heat in the resistor, and less margin for the gates.<br>
<b>Try</b> <code>set transient_load_r 100</code> needs only 28.7 mA, but the edge overshoots to 3.38 V before it settles at 2.87 V.<br>
<code>demo end-resistor</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/half-step-in-the-middle.txt"><img src="img/demos/line-half-step-in-the-middle.png" alt="The series resistor and its trap"></a><br>
<b>The series resistor and its trap</b><br>
A 3.3 V step through 50 Ω, a 15 Ω driver plus 35 Ω in series, into an open line. The open end (dashed) gets one clean step to 3.3 V. The probe in the middle (yellow) waits at 1.65 V for a whole T, the time that the wave takes one way.<br>
<b>Why</b> To the first wave the line is a resistor of Z₀ = 50 Ω, so half the voltage starts out, 1.65 V. The open end reflects all of it, and 1.65 + 1.65 = 3.3 V. The echo ends in the 50 Ω at the driver, and at rest no current flows. This is a series termination. A second gate on the way sees half the supply until the echo passes, right at the switching level of many inputs. Use it for one receiver at the far end.<br>
<b>Try</b> <code>set probe 0.1</code> moves that gate close to the driver, where the half level lasts 1.8 T.<br>
<code>demo half-step-in-the-middle</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/half-wave-is-invisible.txt"><img src="img/demos/line-half-wave-is-invisible.png" alt="A half-wave line hides its own Z₀"></a><br>
<b>A half-wave line hides its own Z₀</b><br>
300 Ω cable, half a wavelength long, between a 50 Ω generator and a 50 Ω load. At the generator the impedance is 50 Ω again, and all the power arrives. In the middle the voltage swells to 3 V and the impedance to 1800 Ω.<br>
<b>Why</b> The impedance along a line repeats every λ/2, whatever its Z₀: the echo has then gone a whole wavelength more and is back in step. Inside, the mismatch remains: Γ = (50 − 300) / (50 + 300) = −0.71, so the highest voltage is 6 times the lowest (SWR 6), 3 V against 0.5 V. A 50 Ω cable would have 0.5 V everywhere. Covers of radar antennas can be made λ/2 thick for this reason. It works at one frequency only.<br>
<b>Try</b> <code>set length_wl 0.475</code> lowers the frequency by 5 %: Z in becomes 51.2 − j46.2 Ω and only 82.8 % of the power arrives.<br>
<code>demo half-wave-is-invisible</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/hundred-watts-swr-4.txt"><img src="img/demos/line-hundred-watts-swr-4.png" alt="100 W at SWR 4: double voltage"></a><br>
<b>100 W at SWR 4: double voltage</b><br>
100 W go through a 50 Ω cable into 200 Ω. The dashed envelopes show the peak values: the voltage lies between 50 and 200 V, the current between 1 and 4 A, and each is highest where the other is lowest.<br>
<b>Why</b> The load reflects Γ = (200 − 50) / (200 + 50) = 0.6 of the voltage. Where the two waves add, the voltage is highest; λ/4 on they subtract, and the current is highest. The SWR is 200 V / 50 V = 4. A matched cable carries 100 W with 100 V and 2 A. Here both peaks are √SWR = 2 times as high, as if 400 W went through a matched cable. The voltage can break the insulation, and the current heats the cable in spots.<br>
<b>Try</b> <code>set load_r 12.5</code> is also SWR 4 and 100 W, but now the 4 A are at the load and the 200 V λ/4 before it.<br>
<code>demo hundred-watts-swr-4</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/long-lossy-line.txt"><img src="img/demos/line-long-lossy-line.png" alt="Long lossy lines always look matched"></a><br>
<b>Long lossy lines always look matched</b><br>
Near the open end, right, R swings up to 221 Ω and X off the scale. Toward the generator, left, the swing dies out round 50 Ω: after 3 λ and 12 dB of loss, one way, the generator sees 56.7 Ω.<br>
<b>Why</b> The echo passes the loss twice, 24 dB in all, so at the input only |Γ| = 10^(−24 / 20) = 0.063 of the voltage comes back, whatever hangs at the end. The impedance there is Z₀ · (1 + Γ) / (1 − Γ) = 56.7 Ω. The generator delivers 2.49 of the 2.5 mW that it can give, and all of it heats the cable, because an open end takes none. A cable that looks matched may only be long.<br>
<b>Try</b> <code>set load short</code> puts the opposite at the end, and the generator still sees 44.1 Ω.<br>
<code>demo long-lossy-line</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/match-at-three-f.txt"><img src="img/demos/line-match-at-three-f.png" alt="A quarter-wave match works at 3f too"></a><br>
<b>A quarter-wave match works at 3f too</b><br>
A 100 Ω section, 3λ/4 long, between a 50 Ω generator and a 200 Ω load. In the lower plot the resistance swings between 200 and 50 Ω and is 50 Ω at the generator, left: 100 % of the power arrive.<br>
<b>Why</b> A section λ/4 long turns a resistance R into Z₀² / R = 100² / 200 = 50 Ω. Another half wavelength changes nothing, because the impedance along a line repeats every λ/2. So λ/4, 3λ/4 and 5λ/4 all match. In metres this is one piece of cable: λ/4 long at f, 3λ/4 long at 3f. It serves both bands, but not what lies between them, and its band at 3f is narrower, measured in per cent.<br>
<b>Try</b> <code>set length_wl 0.5</code> is twice the frequency, where a half wave only repeats the load: Z in = 200 Ω, 64 % arrive.<br>
<code>demo match-at-three-f</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/one-volt-in-fifty-out.txt"><img src="img/demos/line-one-volt-in-fifty-out.png" alt="One volt in, fifty volts out"></a><br>
<b>One volt in, fifty volts out</b><br>
A generator of 1 V and 1 Ω feeds an open line, λ/4 long. The voltage rises from 0 at the generator, left, to 50 V at the open end. The current falls from 1 A to 0.<br>
<b>Why</b> The open end sends the whole wave back. After λ/4 out and λ/4 back it is opposite to the wave that starts, so the input voltage is zero: the line looks like a short, and only the 1 Ω limits the current to 1 A. At the open end the same waves add up to 1 A · Z₀ = 50 V, a gain of Z₀ / Rg = 50. This is resonance: the line stores the energy of many periods. In practice its loss limits the voltage.<br>
<b>Try</b> <code>set length_wl 0.24</code> is 4 % off resonance, and only 15.2 V are left.<br>
<code>demo one-volt-in-fifty-out</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/pulse-that-never-dies.txt"><img src="img/demos/line-pulse-that-never-dies.png" alt="A pulse that never dies"></a><br>
<b>A pulse that never dies</b><br>
A pulse between a source of 0 Ω and an open end. In the bounce diagram, lower left, it runs down the page without getting weaker, and its sign changes at each visit to the source. The picture repeats after 4T, where T is the time one way.<br>
<b>Why</b> Each end reflects Γ = (R − Z₀) / (R + Z₀): −1 at 0 Ω, +1 at the open end, so nothing is lost. The pulse turns over only at the source, once per round trip of 2T, and is the same again after two round trips. A sine wave with the period 4T would meet its own echoes in step. For it the line is λ/4 long: the lowest resonance of a line with one end shorted and the other open.<br>
<b>Try</b> <code>set transient_generator_r 10</code> lets each visit at the source keep only two thirds, Γ = −0.667.<br>
<code>demo pulse-that-never-dies</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/ringing-logic-edge.txt"><img src="img/demos/line-ringing-logic-edge.png" alt="3.3 V logic that reaches 5 V"></a><br>
<b>3.3 V logic that reaches 5 V</b><br>
A 3.3 V step from a strong driver, 15 Ω, into a 15 cm trace that ends at a gate, so nearly open. The gate (dashed blue) sees 5.08 V, then 2.34 V, and takes about a dozen nanoseconds to settle at 3.3 V. T, the time one way, is 1 ns.<br>
<b>Why</b> The first wave is 3.3 V · 50 / 65 = 2.54 V, and the open end doubles it. The driver reflects Γ = (15 − 50) / (15 + 50) = −0.54 of the echo, so it returns with the opposite sign, and each round trip of 2 ns leaves 54 % of the error. 5 V can damage a 3.3 V input, and the dip can switch it twice. A trace needs a resistor when an edge rises faster than the wave gets there and back.<br>
<b>Try</b> <code>set transient_generator_r 50</code> adds 35 Ω in series with the driver, and the first edge ends at 3.3 V and stays.<br>
<code>demo ringing-logic-edge</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/short-makes-pulse.txt"><img src="img/demos/line-short-makes-pulse.png" alt="A short turns steps into pulses"></a><br>
<b>A short turns steps into pulses</b><br>
A 10 V step through 50 Ω into 1 m of shorted cable. The generator end (blue) has 5 V for 2T = 10.1 ns and then 0 V. T is the time one way.<br>
<b>Why</b> For the first 2T the generator cannot know that the cable has an end: it sees Z₀ = 50 Ω and gives half its voltage. The short reflects Γ = −1, and the echo of −5 V cancels the 5 V when it arrives, after 2 · 1 m / (0.66 · c) = 10.1 ns. It then ends in the 50 Ω of the source, so there is one pulse only. Its length is set by the cable, not by electronics: a source of short, exact pulses.<br>
<b>Try</b> <code>set transient_length 0.5</code> halves the cable, so T = 2.53 ns and the pulse lasts 5.05 ns.<br>
<code>demo short-makes-pulse</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/short-that-is-not-there.txt"><img src="img/demos/line-short-that-is-not-there.png" alt="A short circuit that draws no current"></a><br>
<b>A short circuit that draws no current</b><br>
A line λ/4 long, shorted at its end. At the generator, left, the voltage is 1 V and the current zero, as if nothing were connected. At the short, right, the voltage is zero and the current 20 mA.<br>
<b>Why</b> A shorted line of length ℓ shows Z in = j · Z₀ · tan(360° · ℓ / λ), and at λ/4 the tangent is infinite. The generator feeds nothing into it, yet the wave stored in the line swings on, with 1 V / 50 Ω = 20 mA through the short. For direct current it is plain wire. Such a stub can ground an antenna against lightning, or hold the inner wire of a coaxial line, and the signal does not notice, at this one frequency.<br>
<b>Try</b> <code>set length_wl 0.2</code> lowers the frequency by 20 %, and the stub is a coil of j154 Ω that draws 6.2 mA.<br>
<code>demo short-that-is-not-there</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/shorted-line-is-a-coil.txt"><img src="img/demos/line-shorted-line-is-a-coil.png" alt="A shorted line climbs like a coil"></a><br>
<b>A shorted line climbs like a coil</b><br>
A 1 V step through 5 Ω into a shorted line. Lower right, the current climbs in stairs toward 200 mA (dashed). Upper right, the voltage at the generator falls to zero in the same steps of 2T, where T is the time one way.<br>
<b>Why</b> Ohm's law asks for 1 V / 5 Ω = 200 mA, but a wave carries only V / Z₀, and each round trip adds a little more. From far away the stairs follow the curve of a coil, L = Z₀ · T = 50 Ω · 15.16 ns = 758 nH, with the time constant L / Rg = 152 ns = 10T. To a slow signal a shorted line, or any loop of wire, is a coil. A fast one sees each step.<br>
<b>Try</b> <code>set transient_generator_r 10</code> halves the time constant to 5T and the final current to 100 mA. The start is about as steep as before, because the coil is the same.<br>
<code>demo shorted-line-is-a-coil</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/slotted-line.txt"><img src="img/demos/line-slotted-line.png" alt="Measure a load without touching it"></a><br>
<b>Measure a load without touching it</b><br>
The dashed envelope of the voltage lies between V min = 250 mV and V max = 750 mV. The first minimum is 0.150 λ from the load. The probe stands there, and Z is 16.7 Ω without reactance.<br>
<b>Why</b> A slotted line has a slit for a small probe that slides along. SWR = V max / V min = 3 gives the size of the reflection, |Γ| = (3 − 1) / (3 + 1) = 0.5. The place d of the first minimum gives its angle, 720° · d / λ − 180° = −72°. Together they give the load, Z₀ · (1 + Γ) / (1 − Γ) = 39.9 − j50.5 Ω, without touching it. <code>demo slotted-line-load</code> does the same on the Smith chart.<br>
<b>Try</b> <code>set load_x 50.54</code> keeps the SWR and moves the first minimum to 0.350 λ: SWR alone does not know the sign of X.<br>
<code>demo slotted-line</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/swr-5-no-loss.txt"><img src="img/demos/line-swr-5-no-loss.png" alt="SWR 5, and all the power arrives"></a><br>
<b>SWR 5, and all the power arrives</b><br>
10 Ω at the end of a 50 Ω line, and a generator of 250 Ω. The voltage lies between 100 and 500 mV, so the SWR is 5. The readout still says that 100 % of the available power is delivered.<br>
<b>Why</b> The load reflects Γ = (10 − 50) / (10 + 50) = −0.67 of the voltage, so |Γ|² = 44 % of the forward power comes back. But 3λ/4 of line turn 10 Ω into 50² / 10 = 250 Ω, just what this generator needs: the returned wave goes out again, in step with the new one, until all of it is in the load. A high SWR (highest over lowest voltage) by itself costs power only where the line has loss.<br>
<b>Try</b> <code>set loss_db 1</code> brings the loss: 58.6 % arrive, where a matched line with 1 dB would bring 79.4 %.<br>
<code>demo swr-5-no-loss</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/tdr-wet-joint.txt"><img src="img/demos/line-tdr-wet-joint.png" alt="TDR: find the wet joint"></a><br>
<b>TDR: find the wet joint</b><br>
A 1 V step from 50 Ω into 50 Ω cable. The generator end (blue) is what the instrument shows: 0.5 V until 2T = 374 ns, then 0.333 V. T is the time one way.<br>
<b>Why</b> TDR, time domain reflectometry, is radar in a cable. The time tells where: 0.66 · c · 374 ns / 2 = 37 m. The height tells what: Γ = (0.333 − 0.5) / 0.5 = −1/3, and R = 50 · (1 + Γ) / (1 − Γ) = 25 Ω. A fall means too little resistance, a rise too much. If the cable goes on behind the fault, 25 Ω are a leak of 50 Ω, a wet joint, beside the 50 Ω of the cable that follows.<br>
<b>Try</b> <code>set transient_load_open on</code> cuts the cable at the same place, and the echo goes up instead, to 1 V.<br>
<code>demo tdr-wet-joint</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/tenth-of-a-wave.txt"><img src="img/demos/line-tenth-of-a-wave.png" alt="λ/10 is not short"></a><br>
<b>λ/10 is not short</b><br>
A 15 cm trace on a board at 100 MHz, with an open end. The driver, left, holds 1 V. The envelope rises to 1.24 V at the open end, right.<br>
<b>Why</b> The wave on this board runs at half the speed of light (velocity factor 0.5), so λ = 0.5 · c / f = 1.5 m, and 15 cm are λ/10. On an open line the voltage at the end is V in / cos(360° · ℓ / λ) = 1 V / cos 36° = 1.24 V. A wire has one voltage everywhere only if it is much shorter than the wave; λ/20 is a common limit. For logic, use the highest frequency in the edges, not the clock.<br>
<b>Try</b> <code>set length_wl 0.05</code> makes it λ/20, and the far end is only 5 % high, 1.05 V.<br>
<code>demo tenth-of-a-wave</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/wrong-cable-step.txt"><img src="img/demos/line-wrong-cable-step.png" alt="75 Ω cable between 50 Ω boxes"></a><br>
<b>75 Ω cable between 50 Ω boxes</b><br>
A 1 V step between two 50 Ω boxes with 75 Ω cable. It starts with 0.6 V, the load end (dashed) first gets 0.48 V, and after three trips the whole line is within 1 % of the final 0.5 V.<br>
<b>Why</b> The first wave is what source and cable make of 1 V: 75 / (50 + 75) = 0.6 V. Both ends reflect Γ = (50 − 75) / (50 + 75) = −0.2 of what arrives, so the load gets 0.6 V · 0.8 = 0.48 V, and the wave that comes back from the source is 0.2² = 4 % of the first. Two small reflections multiply, so the error is soon gone. A slow signal does not notice the wrong cable; a fast one does.<br>
<b>Try</b> <code>set z0 93</code> takes 93 Ω cable, and the load starts at 0.455 V with a second echo of 9 %.<br>
<code>demo wrong-cable-step</code>
</td>
</tr>
</table>

## Antennas

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/am-towers.txt"><img src="img/demos/antennas-am-towers.png" alt="Two AM towers protect another station"></a><br>
<b>Two AM towers protect another station</b><br>
The azimuth cut of two short masts at 1 MHz, 75 m apart, the second one fed 102° behind the first. The signal is strongest toward 0°. At 150° (yellow line) and 210° there are nulls, marked in pink: the stations that must not be disturbed lie there.<br>
<b>Why</b> Two equal waves cancel where they arrive 180° apart. The phase between them is ψ = kd · cos φ + α. The spacing of 75 m, a quarter of a wavelength, gives kd = 360° · d/λ = 90°, and the feed gives α = −102°. At φ = 150° the path adds 90° · cos 150° = −78°, together −180°: a null. The cosine of 210° is the same, so the nulls come as a pair, one on each side of the row.<br>
<b>Try</b> <code>set phase_deg -90</code> joins both nulls into one at 180°. This pattern is called a cardioid, after its heart shape.<br>
<code>demo am-towers</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/beam-squint.txt"><img src="img/demos/antennas-beam-squint.png" alt="Beam squint: 20 % up, 5° off"></a><br>
<b>Beam squint: 20 % up, 5° off</b><br>
The azimuth cut of 16 dipoles, 15 mm apart, with 90° of phase from one to the next. The row was made for 10 GHz and a beam at 60° (yellow line). At 12 GHz the beam stands at 65.4°, and at 60° the signal is 12.6 dB down.<br>
<b>Why</b> The beam stands where the path to the next element makes up for its phase step: sin δ = (α / 360°) · λ/d, with δ from broadside, the direction at right angles to the row. A phase shifter keeps α = 90° at every frequency, but λ changes. At 10 GHz λ/d = 2 and δ = 30.0°, at 12 GHz λ/d = 1.67 and δ = 24.6°. The beam squints. Cables that delay by a fixed time avoid this: their phase grows with the frequency.<br>
<b>Try</b> <code>set spacing_wl 0.5</code> is the same board at 10 GHz, where 15 mm are half a wavelength: the beam is back at 60°.<br>
<code>demo beam-squint</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/binomial-trap.txt"><img src="img/demos/antennas-binomial-trap.png" alt="Binomial weights do not stop grating lobes"></a><br>
<b>Binomial weights do not stop grating lobes</b><br>
The azimuth cut of eight dipoles 1 λ apart, with binomial amplitudes, in dB. There are no side lobes, but four beams of equal strength: the two wanted ones at 90° and 270°, and two more along the row, at 0° and 180°.<br>
<b>Why</b> Binomial amplitudes are a row of Pascal's triangle, here 1-7-21-35-35-21-7-1. The pattern of the row is then |cos(ψ/2)|⁷, where ψ = 360° · (d/λ) · cos φ is the phase between neighbours. It falls from 1 at ψ = 0 to 0 at 180° without side lobes, but at 360° it is 1 again. With d = λ the direction along the row has ψ = 360°. Such an extra beam is a grating lobe. Only a smaller spacing removes it: at λ/2, ψ ends at 180°.<br>
<b>Try</b> <code>set spacing_wl 0.5</code> leaves one clean beam to each side, 22.9° wide. Then <code>set taper uniform</code> makes it 12.8° wide and 2.2 dB stronger, with side lobes at −12.8 dB.<br>
<code>demo binomial-trap</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/both-ends.txt"><img src="img/demos/antennas-both-ends.png" alt="λ/2 apart, a row fires both ways"></a><br>
<b>λ/2 apart, a row fires both ways</b><br>
Eight sources λ/2 apart, each 180° from the next. Two equal beams leave along the row, one toward +x and one toward −x, each with 9.0 dBi.<br>
<b>Why</b> For a beam along the row (end-fire), each source has to wait until the wave of the one before it arrives. Over λ/2 that is 180°. But 180° late is the same as 180° early, so the sources fit a wave that runs the other way just as well. In the plot below, the shaded part holds all real directions, and it reaches two full peaks, ψ = 0 and ψ = 2π. With less than λ/2 it is narrower and only one peak remains.<br>
<b>Try</b> <code>set spacing_wl 0.4</code> and then <code>set steer_deg 0</code> leaves only the beam toward +x, and the gain rises from 9.0 to 10.9 dBi.<br>
<code>demo both-ends</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/dipole-five-quarter.txt"><img src="img/demos/antennas-dipole-five-quarter.png" alt="1.25 λ: most gain straight ahead"></a><br>
<b>1.25 λ: most gain straight ahead</b><br>
The elevation cut of a dipole 1.25 λ long. The ring at right angles to the wire has 5.16 dBi, 3.0 dB more than a half-wave dipole. Small lobes stand at 31° from the wire (yellow), 10.3 dB down. The sketch shows the current in orange.<br>
<b>Why</b> The current on a thin wire is a standing wave with zeros at both ends. Up to 1 λ all of it flows the same way, and a longer wire gives a flatter ring. At 1.25 λ two half waves of current are 0.75 λ apart, with a short piece of opposite current between them. The distance makes the ring still flatter; the opposite piece weakens it and raises the small lobes. The best length is close to 1.27 λ. Radio amateurs build it as the extended double Zepp.<br>
<b>Try</b> <code>set length_wl 1.5</code> goes too far: the strongest lobes now stand at 43° from the wire, and the gain falls to 3.5 dBi.<br>
<code>demo dipole-five-quarter</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/dipole-two-lambda.txt"><img src="img/demos/antennas-dipole-two-lambda.png" alt="Two λ long: nothing goes broadside"></a><br>
<b>Two λ long: nothing goes broadside</b><br>
The pattern of a dipole 2 λ long: two cones, 57° from the wire above and below, with 4.03 dBi. At right angles to the wire there is nothing, and the azimuth cut is empty. The sketch shows four half waves of current: up, down, down, up.<br>
<b>Why</b> Each half wave of current radiates like a small dipole. At right angles to the wire all four paths are equally long, so the waves add with the signs of their currents: 1 − 1 − 1 + 1 = 0. At an angle θ from the wire the path changes by λ/2 · cos θ from one half wave to the next. At 57° that is 0.27 λ, enough to bring most of the four back into step.<br>
<b>Try</b> <code>set length_wl 1</code> gives a single ring at 90° with 3.82 dBi. Both lengths have a current null at the feed point, so the readout gives no finite resistance there.<br>
<code>demo dipole-two-lambda</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/end-fire.txt"><img src="img/demos/antennas-end-fire.png" alt="End-fire: ten sources push one wave"></a><br>
<b>End-fire: ten sources push one wave</b><br>
The waves of ten sources λ/4 apart, each fed 90° behind the one to its left. To the right they form one strong beam with 10 dBi. To the left (yellow line in the small cuts) there is nothing.<br>
<b>Why</b> A wave needs a quarter of a period for λ/4, and that is 90° of phase. Each source is late by just this much, so the wave that runs to the right passes every source in step with it, and all ten add. To the left the path adds another 90°: neighbours arrive 180° apart and cancel in pairs. For a long row of this kind the directivity is D = 4 · N · d / λ = 4 · 10 · 0.25 = 10, which is 10 dBi.<br>
<b>Try</b> <code>set phase_deg 90</code> lets each source lead instead of lag: the beam leaves to the left.<br>
<code>demo end-fire</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/four-leaf-clover.txt"><img src="img/demos/antennas-four-leaf-clover.png" alt="Exam: d = λ, opposite phases"></a><br>
<b>Exam: d = λ, opposite phases</b><br>
Two dipoles 1 λ apart, driven in opposite phase. The azimuth cut has four equal lobes, at 60°, 120°, 240° and 300°. There are nulls along the row (0°) and at right angles to it (90°).<br>
<b>Why</b> The phase between the two waves is ψ = kd · cos φ + α, with kd = 360° · d/λ = 360° from the path and α = 180° from the feed. At φ = 90° the path adds nothing and 180° remain: a null. Along the row the path adds a full turn, which changes nothing: again a null. The waves add when ψ = 360°, so the path must give 180°: cos φ = 0.5 and φ = 60°. The other lobes follow by symmetry.<br>
<b>Try</b> <code>set phase_deg 0</code> turns the lobes into nulls, and the beams now lie at 0°, 90°, 180° and 270°.<br>
<code>demo four-leaf-clover</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/fox-hunt.txt"><img src="img/demos/antennas-fox-hunt.png" alt="Fox hunt: aim with the null"></a><br>
<b>Fox hunt: aim with the null</b><br>
Two dipoles 0.1 λ apart in opposite phase, at 146 MHz, in dB. In the azimuth cut the beam toward 0° is 91° wide. The null at 90° is narrow: at 88° (yellow), 2° beside it, the signal is 29 dB down.<br>
<b>Why</b> A fox hunt is a search for a hidden transmitter by its direction. The two signals cancel where their paths are equal, at right angles to the line between the dipoles. The voltage follows |sin(18° · cos φ)|. Around the maximum this hardly changes: turning the antenna by 10° costs 0.1 dB. Near the null it is proportional to the angle, so in dB it falls steeply. The hunter turns the antenna until the signal is gone and then knows the line on which the transmitter lies.<br>
<b>Try</b> <code>set phase_deg 170</code> is one cable that is 10° too short: the null moves from 90° to 74°, and the bearing is 16° wrong.<br>
<code>demo fox-hunt</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/hansen-woodyard.txt"><img src="img/demos/antennas-hansen-woodyard.png" alt="Hansen and Woodyard: 2.5 dB more gain"></a><br>
<b>Hansen and Woodyard: 2.5 dB more gain</b><br>
Ten end-fire sources λ/4 apart, each 108° behind the one before instead of 90°. The beam is 39° wide with 12.5 dBi. With 90° it would be 69° wide with 10.0 dBi. The first side lobe (yellow) is higher, −9.1 dB instead of −13.0 dB.<br>
<b>Why</b> With 90° per step all ten waves add fully along the row. Hansen and Woodyard delay each source by 180° / N more, here 18°. Now the waves add to only 64 % even along the row, but beside it they add to much less, so the beam is narrower. Directivity compares the beam with the average over all directions, and that average has fallen more than the beam. In the plot below, the shaded part, which holds all real directions, stops short of the peak at ψ = 0.<br>
<b>Try</b> <code>set phase_deg -120</code> is too much: the lobe at 41° is now stronger than the beam along the row, and the gain falls to 6.7 dBi.<br>
<code>demo hansen-woodyard</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-200-ohm.txt"><img src="img/demos/antennas-j-pole-200-ohm.png" alt="J-pole: a higher tap, more ohms"></a><br>
<b>J-pole: a higher tap, more ohms</b><br>
The plot at the top right shows the impedance at the tap against its height over the short. The resistance (green) crosses 50 Ω at 3.0 cm and reaches 200 Ω at 7.2 cm, the yellow line. There the reactance (pink) is almost zero and the SWR is 1.00.<br>
<b>Why</b> A J-pole is a half-wave wire fed at its end through a section: two wires λ/4 long, shorted at the bottom. There the voltage rises like a sine, from almost 0 at the short to 82 V at the top for 1 W. The power is the same wherever the feeder is connected, so R = V² / (2P) rises like the sine squared. The tap picks the resistance that the feeder needs. 200 Ω suits a 4:1 balun, a transformer from a balanced antenna to 50 Ω coax.<br>
<b>Try</b> <code>set j_pole.feeder_z0 300</code> and then <code>set j_pole.tap_wl 0.044</code> moves the tap to 9 cm, where 300 Ω ribbon cable fits without a balun: SWR 1.07.<br>
<code>demo j-pole-200-ohm</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-70cm.txt"><img src="img/demos/antennas-j-pole-70cm.png" alt="The same rod makes a broader J-pole"></a><br>
<b>The same rod makes a broader J-pole</b><br>
A J-pole of 6 mm rod for 435 MHz, 50 cm tall. In the plot at the bottom right the SWR stays below 2 from 424 to 446 MHz, 5.1 % of the frequency. The same rod at 146 MHz gives 3.5 %.<br>
<b>Why</b> What counts is the thickness in wavelengths. At 435 MHz λ is a third of that at 146 MHz, so the same rod is three times as thick. A thicker wire has more capacitance and less inductance per metre, so its voltage is lower for the same current: the resistance at its end is 2.1 kΩ instead of 3.4 kΩ. It also stores less energy for the power it radiates. A resonance with less stored energy is broader, and so is the match.<br>
<b>Try</b> <code>set j_pole.wire_diameter 2mm</code> moves the best match to 444 MHz, and the SWR at 435 MHz rises to 2.1: every thickness needs its own lengths.<br>
<code>demo j-pole-70cm</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-by-the-book.txt"><img src="img/demos/antennas-j-pole-by-the-book.png" alt="J-pole cut to exactly λ/2 and λ/4"></a><br>
<b>J-pole cut to exactly λ/2 and λ/4</b><br>
A J-pole for 146 MHz with both lengths straight from the textbook, radiator λ/2 and section λ/4. The lowest SWR lies at 143.4 MHz. At 146 MHz (yellow) it is 2.0.<br>
<b>Why</b> At resonance the end of the radiator is a pure resistance. An infinitely thin wire is resonant at λ/2. A real wire has extra capacitance at its ends and acts longer than it is: this 6 mm rod is resonant at 0.4765 λ, so λ/2 is 5 % too long. Its end impedance becomes 1722 − j1670 Ω instead of 3353 − j8 Ω, and the match moves to a lower frequency. Builders cut the wire too long and shorten it until the lowest SWR is where they want it.<br>
<b>Try</b> <code>set j_pole.radiator_wl 0.4765</code> brings the SWR to 1.3, and then <code>set j_pole.section_wl 0.253</code>, a little over λ/4, to 1.0.<br>
<code>demo j-pole-by-the-book</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-ribbon.txt"><img src="img/demos/antennas-j-pole-ribbon.png" alt="A J-pole made of TV ribbon"></a><br>
<b>A J-pole made of TV ribbon</b><br>
A roll-up J-pole of 300 Ω ribbon cable for 146 MHz. The section is 42.5 cm long, the radiator 99.3 cm. The SWR stays below 2 over 3.4 MHz, against 5.1 MHz with 6 mm rods.<br>
<b>Why</b> The ribbon has plastic between its wires, and there the wave runs at only 0.82 of the speed of light. Its wavelength is shorter by the same factor: a quarter wave is 0.82 · 51.3 cm = 42.1 cm. The radiator is a single wire. Its field is almost all in the air, so it keeps its length. The wire is thin, 0.75 mm, which raises the resistance at its end to 6.4 kΩ. The section has to transform more, and that makes the band narrower.<br>
<b>Try</b> <code>set j_pole.section_wl 0.2523</code> is a section cut as if there were no plastic, 51.8 cm long: the SWR rises above 50.<br>
<code>demo j-pole-ribbon</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/mast-downtilt.txt"><img src="img/demos/antennas-mast-downtilt.png" alt="A mobile mast looks 8° down"></a><br>
<b>A mobile mast looks 8° down</b><br>
Eight dipoles in a tall pipe, 0.8 λ apart, at 1.8 GHz. The pattern is a flat disc bent into a shallow cone, 8° below the horizon all round, with 11.1 dBi. No part of the mast is tilted.<br>
<b>Why</b> Each dipole is fed 40° ahead of the one below it. On the way down the wave of the upper dipole has the longer path, by d · sin δ, where δ is the angle below the horizon. At one angle this path uses up the 40°, and all eight add there: sin δ = (40° / 360°) · λ/d = 0.139, so δ = 8.0°. The operator tilts the beam by changing the phases. A lower beam disturbs the next cell less.<br>
<b>Try</b> <code>set steer_deg 90</code> feeds all of them in phase: the disc is flat again, and half of its power leaves above the horizon.<br>
<code>demo mast-downtilt</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/scan-loss.txt"><img src="img/demos/antennas-scan-loss.png" alt="Asked for 30°, got 35.6°"></a><br>
<b>Asked for 30°, got 35.6°</b><br>
Eight dipoles end to end along z, steered to 30° from the wire (yellow line). In the elevation cut the beam stands at 35.6°, although the array factor in the plot below has its peak at 30°.<br>
<b>Why</b> The pattern of an array is the pattern of one element times the array factor, which is the pattern of the same row made of point sources. A half-wave dipole sends nothing along its wire. At 30° from the wire it has 42 % of its full field, and the value grows toward 90°. The product therefore peaks a little closer to 90° than the array factor. A row steered far to one side points wrong for this reason, and it also loses strength.<br>
<b>Try</b> <code>set element isotropic</code> replaces the dipoles by point sources, and the beam stands at 30.0°.<br>
<code>demo scan-loss</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/sparse-row.txt"><img src="img/demos/antennas-sparse-row.png" alt="Five elements that pretend to be seventeen"></a><br>
<b>Five elements that pretend to be seventeen</b><br>
Five dipoles 2 λ apart, a row 8 λ long, as long as seventeen dipoles at λ/2. Its beam at 90° is 5.2° wide, against 6.0° for the seventeen. But eight equal beams leave in the azimuth cut instead of two, and the gain is 9.0 dBi instead of 15.7.<br>
<b>Why</b> The length of the row sets the width of its beam. The spacing sets the number of beams: neighbours are in step wherever d · cos φ is a whole number of wavelengths. With d = 2 λ that is so for cos φ = 0, ±0.5 and ±1, which are eight directions. They share the power, so the gain goes with the number of elements and not with the length. A receiver with such a row sees fine detail, but it cannot tell through which beam a signal came.<br>
<b>Try</b> <code>set elements 17</code> and then <code>set spacing_wl 0.5</code> leaves two beams, the wanted one and its mirror image.<br>
<code>demo sparse-row</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/steer-60.txt"><img src="img/demos/antennas-steer-60.png" alt="Steered 60°, a second beam wakes up"></a><br>
<b>Steered 60°, a second beam wakes up</b><br>
Sixteen dipoles 0.6 λ apart, steered 60° away from broadside, the direction at right angles to the row. That leaves 30° from the row. A second beam, just as strong, leaves to the left at 143°. Both are drawn as dashed lines, with their mirror images.<br>
<b>Why</b> A row has a full beam wherever the path to the next element and its phase step add up to whole turns. From one such direction to the next, cos φ changes by λ/d. Here λ/d = 1.67, and cos 30° − 1.67 = −0.80, which is φ = 143°: a grating lobe. It stays away as long as d is below λ / (1 + sin 60°) = 0.54 λ. For this reason antennas that steer far to the side have elements λ/2 apart.<br>
<b>Try</b> <code>set spacing_wl 0.5</code> and then <code>set steer_deg 30</code> removes the second beam, and the gain rises from 11.0 to 12.9 dBi.<br>
<code>demo steer-60</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/thirty-two.txt"><img src="img/demos/antennas-thirty-two.png" alt="32 elements: 18.5 dBi and 3.2°"></a><br>
<b>32 elements: 18.5 dBi and 3.2°</b><br>
The azimuth cut of 32 dipoles λ/2 apart, all in phase, in dB. The beam is 3.2° wide with 18.5 dBi. The first side lobe (yellow) is 13.2 dB down.<br>
<b>Why</b> Twice as many elements make the row twice as long and its beam half as wide, close to 102° / N at this spacing. The same power in half the angle is 3 dB more gain: 8, 16 and 32 dipoles give 12.4, 15.5 and 18.5 dBi. The side lobes come from the ends of the row, where the amplitude stops suddenly. A longer row stops just as suddenly, so the first side lobe stays near −13 dB. Weaker elements toward the ends, a taper, reduce it.<br>
<b>Try</b> <code>set taper binomial</code> removes the side lobes. The beam grows from 3.2° to 10.9°, and 5 dB of gain are lost.<br>
<code>demo thirty-two</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/tiny-dipole.txt"><img src="img/demos/antennas-tiny-dipole.png" alt="A tiny dipole has almost full gain"></a><br>
<b>A tiny dipole has almost full gain</b><br>
A dipole of λ/20, 2.1 m long at 7.1 MHz. Its pattern is almost that of a half-wave dipole, with 1.76 dBi against 2.15 dBi. The readout under Radiation resistance is very different: 0.49 Ω at the feed against 73 Ω.<br>
<b>Why</b> Directivity tells how the radiated power is spread over the directions, not how much is radiated. Every dipole much shorter than λ has the pattern sin θ and 1.76 dBi. The radiation resistance R = 2P / I² tells how much current the power needs, and it falls with the square of the length: R = 20π² · (L / λ)² = 0.49 Ω. One ohm of loss in the wire and the matching coil then takes two thirds of the power. Losses limit a short antenna, not its pattern.<br>
<b>Try</b> <code>set length_wl 0.5</code> makes the ring only a little flatter (2.15 dBi), but the resistance is 150 times as high, 73 Ω.<br>
<code>demo tiny-dipole</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/two-slits.txt"><img src="img/demos/antennas-two-slits.png" alt="Young&#x27;s two slits, made with antennas"></a><br>
<b>Young's two slits, made with antennas</b><br>
Two sources 2 λ apart, in phase. Along the dashed lines their waves add, and between the lines they cancel. The azimuth cut shows the same as 8 equal beams.<br>
<b>Why</b> The waves add where the two paths differ by a whole number of wavelengths, d · cos φ = m · λ. With d = 2 λ this is so for cos φ = 0, ±0.5 and ±1, and these are eight directions. Where the paths differ by half a wavelength more, crest meets trough and nothing is left. Behind two narrow slits light makes bright and dark stripes for the same reason. Thomas Young used this to show that light is a wave.<br>
<b>Try</b> <code>set phase_deg 180</code> swaps beams and nulls: there is now a null straight ahead, at 90°.<br>
<code>demo two-slits</code>
</td>
</tr>
</table>

## Field 3-D

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/antiphase-pair.txt"><img src="img/demos/field-antiphase-pair.png" alt="Antiphase: power leaves along the row"></a><br>
<b>Antiphase: power leaves along the row</b><br>
Two upright dipoles λ/2 apart, one fed with the opposite sign of the other. The plane is dark along the line midway between them and bright along the row, where most of the dots go; the dots are power on its way out. Directivity 2.80.<br>
<b>Why</b> Two waves add up where they arrive in step and cancel where one is half a period late. In the plane midway between the dipoles both paths are equal, so the opposite signs remain and the waves cancel. Along the row one wave has λ/2 further to go. That is another half period, both are in step again, and E doubles. The directivity D, the power in the best direction over the average, is 2.80, against 1.64 for one dipole.<br>
<b>Try</b> <code>set field.spacing_wl 0.125</code>: this is the W8JK antenna of radio amateurs. The two waves now nearly cancel in every direction, yet D rises to 3.93, because D compares directions and not strengths.<br>
<code>demo antiphase-pair</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/binomial.txt"><img src="img/demos/field-binomial.png" alt="Five dipoles without side lobes"></a><br>
<b>Five dipoles without side lobes</b><br>
Five upright dipoles, λ/2 apart, and the power that arrives at the walls. The wall in front of the row has one bright band that fades to dark on both sides, with no second one. Directivity 7.85.<br>
<b>Why</b> The dipoles carry currents of 1 : 4 : 6 : 4 : 1, the coefficients of (1 + x)⁴. Let ψ be the phase between the waves of two neighbours in some direction. The five waves then add up to cos⁴(ψ/2), which has one maximum and falls to zero without rising again. So there are no side lobes, the weaker beams beside the main one. The price is a wider beam: the outer dipoles do little, and the row acts as a shorter one.<br>
<b>Try</b> <code>set field.taper uniform</code>: with five equal currents the beam gets narrower, 21° instead of 30°, and the directivity rises to 10.6, but side lobes 12 dB below the beam appear beside it.<br>
<code>demo binomial</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/e-spins.txt"><img src="img/demos/field-e-spins.png" alt="A straight wire makes E spin"></a><br>
<b>A straight wire makes E spin</b><br>
Each small loop is the path that the tip of E draws in one period, round a short upright dipole. About 0.3 λ to the left and right of its axis the loops are nearly circles. On the axis and straight beside the dipole they are lines.<br>
<b>Why</b> Near a wire E has two parts: one across the ray from the dipole, which becomes the wave, and one along the ray, which falls faster, as 1/r². The second is about a quarter period late. Two swings at right angles, 90° apart in time, draw an ellipse, or a circle if they are equally large: at kρ = 2, with k = 2π/λ, so ρ = 0.32 λ from the axis. Farther out only the part across the ray is left, and E swings on a line.<br>
<b>Try</b> <code>set field.element dipole</code>: a half-wave wire has round loops too, beside its two ends and beyond them. Straight out from its middle E still swings on a line.<br>
<code>demo e-spins</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/endfire.txt"><img src="img/demos/field-endfire.png" alt="Push the phase too far, on purpose"></a><br>
<b>Push the phase too far, on purpose</b><br>
Ten upright dipoles λ/4 apart, with a phase step of −108° from each to the next. The yellow dots, the strongest power, leave along the row to one side; the blue ones go into weaker side lobes. Directivity 22.7.<br>
<b>Why</b> A step of −kd = −360° · d/λ = −90° makes each dipole late by just the time that the wave needs to reach it. Along the row all ten waves are then in step, and the directivity D is 12. Hansen and Woodyard add 180° / 10 = 18°. Straight ahead the waves now reach only 64 % of their full sum, but to the side they fall off sooner, so the beam is narrow and D = 22.7. The side lobes rise from −13 dB to −9 dB.<br>
<b>Try</b> <code>set field.phase_deg -90</code>: D falls to 12, and seen from above the beam widens from 39° to 69° between its half-power points.<br>
<code>demo endfire</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/energy-twice.txt"><img src="img/demos/field-energy-twice.png" alt="Energy passes twice per period"></a><br>
<b>Energy passes twice per period</b><br>
The energy density round an upright half-wave dipole, on a plane through its middle. The bright rings are λ/2 apart, and they move outward.<br>
<b>Why</b> A field holds the energy u = ½ε|E|² + ½μ|H|² in each cubic metre. The square does not know the sign: a crest with E up and a trough with E down hold the same energy. Each wavelength has one crest and one trough, so there are two bright rings per λ, and at any fixed place the energy passes twice per period. The power from a 50 Hz socket pulses at 100 Hz for the same reason.<br>
<b>Try</b> <code>set field.slice.quantity ez</code>: E itself, with its sign in the colour. Now the rings of one colour are a full λ apart.<br>
<code>demo energy-twice</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/faster-than-light.txt"><img src="img/demos/field-faster-than-light.png" alt="Crests that outrun light"></a><br>
<b>Crests that outrun light</b><br>
A dipole lies 3 λ below the coloured plane. The rings on the plane are wide in the middle and closer together outside. Watch them race out from the middle, while the green dots, the power, move at c.<br>
<b>Why</b> A crest is a sphere that grows at c. The plane cuts it in a ring of radius ρ, with ρ² = r² − (3 λ)² and r the distance from the dipole. So the ring grows at c · r/ρ, which is more than c: 1.41 c at ρ = 3 λ and 1.12 c at 6 λ. This is a phase velocity, the speed of a pattern. Energy and messages go along the rays, at c. In a waveguide the crests outrun light in the same way.<br>
<b>Try</b> <code>set field.slice.offset_wl 0</code>: the plane now cuts through the dipole. The rings are λ apart everywhere and move at c.<br>
<code>demo faster-than-light</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/garden-hose.txt"><img src="img/demos/field-garden-hose.png" alt="A radar beam like a garden hose"></a><br>
<b>A radar beam like a garden hose</b><br>
Sixteen dipoles swing their beam 45° to either side and back in 100 periods, without moving themselves. The grey line shows where the row points now, the yellow one where the beam has got to: it is curved, and the waves are bright along it.<br>
<b>Why</b> Phased radars and 5G masts steer like this: each dipole gets its own phase, and the waves add up in the direction where these make up for the longer path. A wave keeps the phase it was sent with and flies on at c. What arrives 23 λ away left 23 periods ago, when the row pointed elsewhere. So each wave flies straight, and only the jet they form is bent. The bright spot on a wall that far away moves at up to 1.14 c. Nothing outruns light there: every place is lit by other waves. Real radars swing far more slowly, so their beams look straight.<br>
<b>Try</b> <code>set field.swing.periods 1000</code>: the swing is slow now, and the beam almost straight. With <code>set field.swing.periods 40</code> it snakes, and the spot reaches 2.8 c.<br>
<code>demo garden-hose</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/halfwave-near.txt"><img src="img/demos/field-halfwave-near.png" alt="Beside a half-wave dipole, H rules"></a><br>
<b>Beside a half-wave dipole, H rules</b><br>
A probe 0.07 λ from the middle of a half-wave dipole shows E (blue), H (orange) and the mean power (green). The readout gives |E|/|H| = 102 Ω and 0° between E and H.<br>
<b>Why</b> In a plane wave |E|/|H| is 377 Ω. At the middle of this wire the current is largest, and so is H, while E comes from the two ends, where the charge gathers. At a distance ρ from the middle |E|/|H| = 377 Ω · ρ / √(ρ² + (λ/4)²), which is 102 Ω at 0.07 λ. The waves of both ends have equal paths to this plane, so E and H stay in phase, and all power flows outward, however close the probe is.<br>
<b>Try</b> <code>set field.element hertzian</code>: a very short dipole at the same place gives 720 Ω and 85° between E and H. Its field mostly stores energy, as in a capacitor.<br>
<code>demo halfwave-near</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/hertz-loops.txt"><img src="img/demos/field-hertz-loops.png" alt="How a wave breaks off an antenna"></a><br>
<b>How a wave breaks off an antenna</b><br>
Lines of E round an upright half-wave dipole, blue where E points down and orange where it points up. New lines grow out of the wire, close up into loops and let go of it twice in each period. The loops then travel outward, one λ/2 behind the other.<br>
<b>Why</b> A line of E can end only on charge. The current carries charge up and down the wire, and twice per period both halves are neutral for a moment. No line can end there then, so each one has closed on itself and is free. From there on no charge is needed: the changing E makes H, the changing H makes E, and the loop goes on at c. Heinrich Hertz drew this picture in 1889. Between two neighbouring lines there is always the same flux.<br>
<b>Try</b> <code>set field.slice.on on</code> and drag the view to see the plane through the middle: its orange and blue rings are the places where the lines cross it. Then <code>set field.length_wl 1.5</code>: the wire holds three half waves of current, and three sets of loops leave it.<br>
<code>demo hertz-loops</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/huygens.txt"><img src="img/demos/field-huygens.png" alt="Huygens: points make a flat front"></a><br>
<b>Huygens: points make a flat front</b><br>
32 point sources in a row, λ/4 apart and in phase. The crests that leave the row are straight and as wide as the row; only round its two ends are they circles.<br>
<b>Why</b> Huygens' rule: every point of a wavefront sends out a round wave, and the sum of all these waves is the next wavefront. In front of the row the round waves of neighbours arrive nearly in step and add up to a straight crest. Beyond the ends they arrive with all phases and mostly cancel. What is left there are the circles of the last few points. This spreading at an edge is diffraction, and every beam of limited width has it.<br>
<b>Try</b> <code>set field.elements 1</code>: a single point, and nothing but circles.<br>
<code>demo huygens</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/long-wire.txt"><img src="img/demos/field-long-wire.png" alt="A 3 λ wire paints three belts"></a><br>
<b>A 3 λ wire paints three belts</b><br>
The power of an upright dipole 3 λ long, painted on a globe of radius 11 λ. There are three bright belts. The strongest two are 46° from the wire, up and down; the one at the equator is 2.7 dB weaker.<br>
<b>Why</b> The current on the wire stands in half waves of λ/2, six on 3 λ, and neighbours mostly flow in opposite directions. Toward the equator all six waves have equal paths, so four of them cancel in pairs and two are left. Toward the wire the longer path from one half wave to the next makes up for the opposite sign, and more of them add up. So a long wire is not a strong antenna straight out to the side.<br>
<b>Try</b> <code>set field.length_wl 2.5</code>: five belts, and the strongest is only 32° from the wire.<br>
<code>demo long-wire</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/near-field-ends.txt"><img src="img/demos/field-near-field-ends.png" alt="Where the near field ends"></a><br>
<b>Where the near field ends</b><br>
A probe at r = λ/2π = 0.16 λ beside a very short dipole. The readout gives |E|/|H| = 266 Ω and 45° between E and H. The small plot shows |E|/|H| on the way out along the ray.<br>
<b>Why</b> The field of a short dipole has parts that fall as 1/r and carry power away, and parts that fall as 1/r² and 1/r³ and only store energy round it. They are equal at r = λ/2π. Closer in the dipole acts as a capacitor: |E|/|H| is large and E and H are 90° apart. Far out there is a wave, 377 Ω and 0°. At λ/2π the phase is just between, 45°. A sensor closer than that measures stored field, not radiation.<br>
<b>Try</b> <code>set field.probe.offset_wl [1, 0, 0]</code>: one wavelength out it is 367 Ω and 0.2°, a wave in nearly every respect.<br>
<code>demo near-field-ends</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/off-the-end.txt"><img src="img/demos/field-off-the-end.png" alt="Off the end of the wire"></a><br>
<b>Off the end of the wire</b><br>
A probe 1.2 λ above a very short dipole, right on its axis. It shows E along the ray and no H. The arrows of mean power shrink to nothing toward the axis.<br>
<b>Why</b> The wave of a short dipole goes as sin θ / r, with θ the angle from the wire: a current radiates only as far as you see it from the side. On the axis θ = 0, so there is no wave. The E that is left belongs to the charges at the ends of the wire. It points along the ray, falls as 1/r² and has no H, so there is no power, S = E × H. An upright aerial is therefore weak straight above itself.<br>
<b>Try</b> <code>set field.probe.offset_wl [1.2, 0, 0]</code>: as far away, but beside the wire. E is 3.7 times as strong and comes with its H, |E|/|H| = 370 Ω.<br>
<code>demo off-the-end</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/too-close.txt"><img src="img/demos/field-too-close.png" alt="Too close to measure this antenna"></a><br>
<b>Too close to measure this antenna</b><br>
Twelve dipoles in phase and a probe 7 λ in front of their middle. The crests there are nearly straight, but in the readout E is 6.4 dB below what the far pattern promises.<br>
<b>Why</b> A pattern holds only where the paths from all dipoles to the probe are nearly equal. Here the outer ones, 2.75 λ from the middle, have 0.52 λ further to go, so their waves arrive opposite to those of the middle and take away from the sum. The usual limit allows λ/16. That needs a distance of 2D²/λ, with D the length of the antenna: 61 λ here, 61 m at 300 MHz. Large antennas are therefore often measured up close, and their pattern is computed.<br>
<b>Try</b> <code>set field.elements 4</code>: the shorter row has its far field from 5 λ on, and the same probe reads only 0.1 dB low.<br>
<code>demo too-close</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/tower-downtilt.txt"><img src="img/demos/field-tower-downtilt.png" alt="How a cell tower looks down"></a><br>
<b>How a cell tower looks down</b><br>
A mast of eight dipoles, 0.8 λ apart, seen from the side. The bright part of the waves leaves 8° below the horizon, to the left and to the right alike. Directivity 12.8.<br>
<b>Why</b> Each dipole is fed 40° ahead of the one below it. Their waves are in step where a longer path makes up for that lead: 360° · (d/λ) · sin β = 40°, with β the angle below the horizon. With d = 0.8 λ this gives β = 8°. The mast stands upright, so it is 8° on every side at once. The beam is 8° thick as well. A cell tower looks down like this, so that its power reaches its own cell and not the next one.<br>
<b>Try</b> <code>set field.phase_deg 0</code> and <code>set field.tilt_deg 8</code>: a mast that leans and has no phase step. It looks down on the right and up on the left.<br>
<code>demo tower-downtilt</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/two-beams.txt"><img src="img/demos/field-two-beams.png" alt="One phase step, two beams"></a><br>
<b>One phase step, two beams</b><br>
Four dipoles λ apart, each with the opposite sign of its neighbour. The wall in front of the row has two bright bands, 30° to the left and right of the middle, and is dark in the middle.<br>
<b>Why</b> Neighbours are in step in the directions where the path of one is longer by λ/2, as that makes up for the opposite sign: d · sin φ = λ/2, with φ the angle from straight ahead. With d = λ this holds at φ = 30° on both sides, so there are two equal beams. Straight ahead all paths are equal and the four waves cancel in pairs. A second full beam is called a grating lobe. A distance below λ/2 avoids it for every phase step.<br>
<b>Try</b> <code>set field.spacing_wl 0.5</code>: with λ/2 between the dipoles the two beams move to the ends of the row.<br>
<code>demo two-beams</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/two-lambda-dipole.txt"><img src="img/demos/field-two-lambda-dipole.png" alt="The dipole that is deaf broadside"></a><br>
<b>The dipole that is deaf broadside</b><br>
An upright dipole 2 λ long, with arrows of mean power. Four beams leave at 57° from the wire. Straight out from the middle the arrows are small and soon vanish. Directivity 2.53.<br>
<b>Why</b> The current on the wire stands in half waves of λ/2. On 2 λ there are four of them, two that flow up and two that flow down. Straight out from the middle all four have equal paths, so their waves cancel. At an angle the paths differ, which makes up for the opposite signs, and they add up best at 57° from the wire. An antenna receives in the same directions in which it sends, so this one is deaf straight to the side.<br>
<b>Try</b> <code>set field.length_wl 1</code>: at half the length all of the current flows one way, and the beam goes straight out, with a directivity of 2.41.<br>
<code>demo two-lambda-dipole</code>
</td>
</tr>
</table>

## Ultrasound

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/arago-spot.txt"><img src="img/demos/ultrasound-arago-spot.png" alt="Loud in the middle of the shadow"></a><br>
<b>Loud in the middle of the shadow</b><br>
A flat 40 kHz wave comes from the left and meets a hard strip 32 mm wide, which is 3.7 λ. Behind the strip are two dark lines. Between them, on the axis, the stripes of the wave are back.<br>
<b>Why</b> An edge sends sound into the shadow behind it: this bending of waves is called diffraction. The axis is equally far from both edges, so the two waves from there arrive in step and add up to sound. To the side, one path is longer. Where the difference is about half a wavelength (λ/2 = 4.3 mm), a crest meets a trough and they cancel: a dark line. Behind a round disc the whole rim adds up in this way; for light this is the Arago spot.<br>
<b>Try</b> <code>set ultrasound.time.show peak</code>: the loudest pressure so far, with the bright line down the middle of the shadow.<br>
<code>demo arago-spot</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-cone.txt"><img src="img/demos/ultrasound-bat16-cone.png" alt="bat16 cannot tell up from down"></a><br>
<b>bat16 cannot tell up from down</b><br>
The beam of bat16, a row of 16 microphones, steered to 30°. It is no pencil but a bent sheet, and it cuts the plane 10 cm in front of the row in a curved band, the yellow one.<br>
<b>Why</b> A row compares arrival times. From one microphone to the next the path differs by d · cos β, where d is the spacing and β the angle between the sound and the row itself. All directions with the same β form a cone round the row, and the row cannot tell them apart. Here β is 90° − 30° = 60°. The picture shows the row sending, but an array listens with the same pattern. To tell up from down, a second row must stand across the first.<br>
<b>Try</b> <code>set ultrasound.drive.off_axis_deg 0</code>: the cone opens into a flat fan, and the band becomes straight.<br>
<code>demo bat16-cone</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-endfire.txt"><img src="img/demos/ultrasound-bat16-endfire.png" alt="bat16 cannot look along itself"></a><br>
<b>bat16 cannot look along itself</b><br>
bat16, a row of 16 microphones, is steered to 75°. In the pattern, bottom left, the beam does not end: at 90°, in line with the row, it is still within 1.2 dB of its peak. At −90° there is a second beam, only 1.4 dB weaker.<br>
<b>Why</b> The width of a beam depends on the length of the row as seen from its direction, D · cos θ. Straight ahead the beam is 8.7° wide, at 45° it is 12.3°, and at 75° only a quarter of the length is left. The second beam comes from the spacing of λ/2. In line with the row, the waves of two neighbours are half a period apart, and half a period early is the same as half a period late. So both ends of the row look nearly alike.<br>
<b>Try</b> <code>set ultrasound.drive.off_axis_deg 60</code>: just usable, 18° wide and with the back quiet again.<br>
<code>demo bat16-endfire</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-horseshoe.txt"><img src="img/demos/ultrasound-bat16-horseshoe.png" alt="bat16 hears a horseshoe bat twice"></a><br>
<b>bat16 hears a horseshoe bat twice</b><br>
A greater horseshoe bat calls near 82 kHz. At that pitch bat16, a row of 16 microphones steered to 30°, has two beams of the same strength, one at 30° and one at −28°.<br>
<b>Why</b> The microphones add up in the wanted direction, and also where the path from one to the next differs by a whole wavelength more. Such a copy of the beam is a grating lobe. It lies at sin θ₂ = sin θ₁ − λ/d. Here λ is 4.2 mm and the spacing d is 4.3 mm, so sin θ₂ = 0.50 − 0.98 = −0.48, about −28°. An echo from there looks like one from 30°. With a spacing below λ/2 there is no copy at any angle.<br>
<b>Try</b> <code>set ultrasound.array.frequency 45kHz</code>: a common pipistrelle. The spacing is 0.56 λ, and there is one beam up to 51°.<br>
<code>demo bat16-horseshoe</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-uneven-gaps.txt"><img src="img/demos/ultrasound-bat16-uneven-gaps.png" alt="Half of bat16, without the ghost"></a><br>
<b>Half of bat16, without the ghost</b><br>
Eight of the 16 microphones of bat16 are off, marked with a cross. The pattern, bottom left, has one beam at 30°, 9.6° wide. The worst lobe beside it is 8.5 dB down.<br>
<b>Why</b> With every second microphone off, all gaps are one wavelength, and a second full beam appears, a grating lobe: another direction that suits every gap. Here the gaps are 1, 2, 3 and 4 times λ/2, and only the wanted direction suits them all. The width of the beam comes from the length of the row, which is the same, so it is as sharp as with all 16 (10.0°). The price is paid beside it: the other lobes rise from 13 dB below the beam to 8.5 dB.<br>
<b>Try</b> <code>set ultrasound.array.dead_elements [1, 3, 5, 7, 9, 11, 13, 15]</code>: every second one off is also eight, and a full second beam appears at −30°.<br>
<code>demo bat16-uneven-gaps</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/blind-zone.txt"><img src="img/demos/ultrasound-blind-zone.png" alt="Why a sensor is blind up close"></a><br>
<b>Why a sensor is blind up close</b><br>
One transducer with Q = 20 and a rod 10 cm in front of it. In the signal below, the transducer is still ringing when the echo of the rod comes in at 10 cm. The whole strip is grey, because this sensor is blind up to 20.7 cm.<br>
<b>Why</b> A transducer is a resonator, like a bell. After the burst its swing falls to 37 % every Q/π periods, here 6.4 periods. The scale below shows range, r = c · t / 2, because the sound goes there and back; 6.4 periods are 27 mm on it. A near echo comes back while the ringing is still loud, and is lost in it. Every sensor that sends and listens with one part has such a blind zone. A lower Q makes it shorter.<br>
<b>Try</b> <code>set ultrasound.time.q 5</code>: now it is quiet after 6.5 cm, and the echo stands alone.<br>
<code>demo blind-zone</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/chirp.txt"><img src="img/demos/ultrasound-chirp.png" alt="A chirp tells two rods apart"></a><br>
<b>A chirp tells two rods apart</b><br>
Two rods, one 45 mm further away than the other, and a chirp that takes up 103 mm of range. In the signal, blue, the two echoes run into each other. The matched filter, orange, shows a peak for each, at 206 mm and 252 mm. The third, weaker peak went from rod to rod.<br>
<b>Why</b> A chirp is a tone that glides, here through 24 kHz round 40 kHz. The matched filter compares it with the echo at every delay; only at the right one do all its frequencies fit. So the width of the peak depends on the bandwidth B, about c / (2 · B) = 7 mm, not on the length. Here it is about 20 mm, because the chirp fades in and out. A long signal carries much energy, a wide band gives sharp ranges: bats and radars use both.<br>
<b>Try</b> <code>set ultrasound.time.chirp_span 0</code>: the same length on one frequency gives one wide lump for both rods.<br>
<code>demo chirp</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/co2-lens.txt"><img src="img/demos/ultrasound-co2-lens.png" alt="A balloon of CO₂ focuses sound"></a><br>
<b>A balloon of CO₂ focuses sound</b><br>
A flat 40 kHz wave comes from the left and passes a balloon of CO₂, 50 mm wide. The colour is the loudest pressure so far: behind the balloon there is a bright streak.<br>
<b>Why</b> Sound travels at 267 m/s in CO₂ and at 344 m/s in air. The middle of the wave has the longest path through the balloon, so it falls behind the edges. The front becomes hollow and runs together behind the balloon, as light does behind a glass ball. The ratio of the speeds, 344 / 267 = 1.29, is the refractive index. The balloon is only 5.8 wavelengths wide, too small for a sharp point, so the focus is a long streak.<br>
<b>Try</b> <code>set ultrasound.time.paint '[[0, 0.045, 0.025, "helium"]]'</code>: sound is faster in helium, and the same balloon now spreads it and leaves a shadow.<br>
<code>demo co2-lens</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/corner.txt"><img src="img/demos/ultrasound-corner.png" alt="A corner always sends sound back"></a><br>
<b>A corner always sends sound back</b><br>
A right-angled corner, turned by 32°. A clear echo comes back to the row all the same: about 0.4 p₀ in the signal below, p₀ being the pressure at the face of the elements.<br>
<b>Why</b> A wall is a mirror for sound: the angle at which the wave leaves is the angle at which it came. One wall sends it back only if it faces the source. Two walls at 90° turn the direction twice, together by 180°, however the corner stands. So every wave that meets both walls goes back the way it came. The radar reflectors on boats use this, with three walls instead of two.<br>
<b>Try</b> <code>set ultrasound.time.obstacle wall</code> and <code>set ultrasound.time.obstacle_turn_deg 32</code>: a wall turned as much throws the sound away, and the echo is 20 times smaller.<br>
<code>demo corner</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/dish.txt"><img src="img/demos/ultrasound-dish.png" alt="A dish makes circles flat"></a><br>
<b>A dish makes circles flat</b><br>
The middle element of the row sends a short burst. A dish in the shape of a parabola stands 90 mm in front of it. The burst goes out as a circle and comes back as a flat front, as wide as the dish.<br>
<b>Why</b> The element sits in the focus of the parabola. From there every path to the dish and straight back to the row has the same length, 2 · 90 mm = 180 mm. So all parts of the wave come back at the same time, and that is a flat front, a beam that hardly spreads. It works backwards too: a flat wave that falls into a dish meets in the focus. A dish antenna sends in the first way and receives in the second.<br>
<b>Try</b> <code>set ultrasound.array.dead_elements []</code>: all 23 elements send a flat wave, and the dish gathers it at the middle of the row.<br>
<code>demo dish</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/double-slit.txt"><img src="img/demos/ultrasound-double-slit.png" alt="Young&#x27;s two slits, with sound"></a><br>
<b>Young's two slits, with sound</b><br>
A flat 40 kHz wave comes from the left and meets a hard wall with two gaps, 26 mm or 3 λ apart. Behind it are dark lines at 9.6° and at 30°, on both sides.<br>
<b>Why</b> Each gap sends out a round wave, and the two overlap. In a direction θ the path from one gap is longer by d · sin θ, d being the distance between the gaps. If that is λ/2 or 3 · λ/2, a crest meets a trough and the waves cancel: sin θ = 1/6 gives 9.6°, sin θ = 3/6 gives 30°. If it is a whole number of λ, they add. Young showed in this way that light is a wave.<br>
<b>Try</b> <code>set ultrasound.array.frequency 80kHz</code>: the gaps are now 6 λ apart, and the first dark lines move in to 4.8°.<br>
<code>demo double-slit</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/focus-too-far.txt"><img src="img/demos/ultrasound-focus-too-far.png" alt="You cannot focus beyond the near field"></a><br>
<b>You cannot focus beyond the near field</b><br>
A board of 6 × 6 elements, told to focus at 35 cm, where the cross is. The level along the beam, bottom right, has its last peak at 11 cm and is 7 dB lower at the target.<br>
<b>Why</b> To focus, each element fires so that all waves reach the target in step. That works only if they would not be in step anyway. Near the board the paths from the middle and from the corners differ much; far away they are nearly equal, with or without delays. The border is the near-field length, for a square of width D about 1.36 · D² / (4 · λ), here 14 cm. Beyond it the beam spreads whatever the delays do, and a focus is no more than a beam.<br>
<b>Try</b> <code>set ultrasound.drive.target [0, 0, 0.08]</code>: inside the near field it works, a spot 15 mm wide and 12 dB louder.<br>
<code>demo focus-too-far</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/hifu-grain.txt"><img src="img/demos/ultrasound-hifu-grain.png" alt="A hot grain and its six ghosts"></a><br>
<b>A hot grain and its six ghosts</b><br>
331 elements at 1 MHz press 5.6 MPa into a grain 3 mm wide and 22 mm long, 8 cm deep in tissue. Six smaller spots stand round it in the plane of the focus, only 7 to 8 dB weaker.<br>
<b>Why</b> The elements stand 4 mm or 2.6 λ apart in a regular pattern. So there are six more directions in which all paths differ by whole wavelengths and every element adds up again: grating lobes, 26° off the axis. Each element is loudest straight ahead, and only that keeps them lower. HIFU, high-intensity focused ultrasound, heats and destroys tissue in the grain. The heat goes with the square of the pressure, so a spot 8 dB down still gets a sixth of it, in healthy tissue.<br>
<b>Try</b> <code>set ultrasound.array.layout spiral</code> and <code>set ultrasound.array.elements 256</code>: nothing repeats any more, and the six spots melt into a ring, more than 13 dB down.<br>
<code>demo hifu-grain</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/levitator.txt"><img src="img/demos/ultrasound-levitator.png" alt="The standing wave that holds beads"></a><br>
<b>The standing wave that holds beads</b><br>
A 40 kHz row and a hard wall 43 mm in front of it. The colour is the loudest pressure so far: bright bands, and between them dark lines 4.3 mm apart with almost no pressure.<br>
<b>Why</b> The wave to the wall and its reflection run through each other. At places half a wavelength apart they are always opposite and cancel: the nodes. Between them they always add. The pattern stands still, so it is called a standing wave. With λ = 8.6 mm the dark lines are 4.3 mm apart, and ten such steps fit between row and wall. Loud sound pushes a small, light bead towards the nearest node. A levitator holds its beads there against their weight.<br>
<b>Try</b> <code>set ultrasound.array.frequency 25kHz</code>: the lines move apart to 6.9 mm, half of the new wavelength.<br>
<code>demo levitator</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/moth.txt"><img src="img/demos/ultrasound-moth.png" alt="The moth beside the tree"></a><br>
<b>The moth beside the tree</b><br>
One shot, heard by 16 microphones. The bright spot is a tree, 1 m away. The string of spots on both sides of it is false, except for one: a moth sits in the ring on the right, 30° beside the tree and 22 dB weaker.<br>
<b>Why</b> A row in which all elements count the same also hears a little beside its beam. These side lobes are 13 dB down next to the beam and about 20 dB down at 30°. Each one draws a copy of the strong echo at the same range, and there the copies are as loud as the moth. A Hann window lets the elements count less towards the ends of the row. The side lobes almost vanish, but the row acts as if it were shorter, so the beam gets wider.<br>
<b>Try</b> <code>set ultrasound.imaging.receive_window hann</code>: the string vanishes and the moth stays, for a tree that is 25 cm wide instead of 15.<br>
<code>demo moth</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/near-field-peaks.txt"><img src="img/demos/ultrasound-near-field-peaks.png" alt="A silent spot before a loud disc"></a><br>
<b>A silent spot before a loud disc</b><br>
A disc of 91 parts, 12 mm wide, all in phase, in water at 1 MHz. The level along the beam, bottom right, dips by 25 dB at 11 mm: a silent spot on the axis. The last and loudest place is at 24 mm.<br>
<b>Why</b> Seen from the axis, the rim is further away than the middle. Where the difference is one whole wavelength, 1.48 mm, the parts of the disc cancel each other: silence. Where it is half a wavelength, they add up best. The last such place is at a² / λ, a being the radius: 6² / 1.48 = 24 mm. There the near field ends, and beyond it the beam spreads evenly. The dashed line marks this place.<br>
<b>Try</b> <code>set ultrasound.array.frequency 2MHz</code>: both move out to twice the distance, 24 mm and 49 mm.<br>
<code>demo near-field-peaks</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/one-bit-phases.txt"><img src="img/demos/ultrasound-one-bit-phases.png" alt="One-bit phases make a twin beam"></a><br>
<b>One-bit phases make a twin beam</b><br>
16 elements steered to 25° with only two phases, 0° and 180°: two colours in the picture of the array. The pattern has two equal beams, near 24° and −24°, and 3.9 dB are lost.<br>
<b>Why</b> To steer to one side, the phase must grow along the row; to steer to the other side, it must fall. A driver that can only swap its two wires makes 0° or 180°, plus or minus. Growing and falling phases are then rounded to the same signs, so the row sends equally to both sides. With N phases a beam keeps sin(π/N) / (π/N) of its pressure: 2/π = 0.64 for two, which is 3.9 dB less.<br>
<b>Try</b> <code>set ultrasound.drive.phase_steps 4</code>: with quarter turns the twin is gone, the loss is 0.8 dB and the worst lobe 8.6 dB down.<br>
<code>demo one-bit-phases</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/phases-only.txt"><img src="img/demos/ultrasound-phases-only.png" alt="Phases alone cannot steer short bursts"></a><br>
<b>Phases alone cannot steer short bursts</b><br>
The row is aimed at 30° and sends bursts of 3 cycles. All elements start at the same time, with the right phases. Along the dashed line there is no short burst but a long smear, more than twice as long.<br>
<b>Why</b> To send at an angle, the far end of the row has to make up a path of D · sin θ, here 64 mm · 0.5 = 32 mm or 3.7 λ. A phase can shift a wave only within one period. In a steady tone nobody notices that whole periods are missing, but the burst from the far end arrives 3.7 periods after the one from the near end. The bursts are 3 periods long, so the two do not even overlap. Short bursts need true time delays.<br>
<b>Try</b> <code>set ultrasound.time.true_delays on</code>: now the elements also start one after the other, and the burst flies along the line in one piece.<br>
<code>demo phases-only</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/piston-lobes.txt"><img src="img/demos/ultrasound-piston-lobes.png" alt="Big against the wave, narrow in beam"></a><br>
<b>Big against the wave, narrow in beam</b><br>
One 10 mm transducer at 150 kHz. In the pattern, bottom left, the beam is 19° wide. The first silent direction is at 16°, and the ring beside it, at 22°, is 17.6 dB down.<br>
<b>Why</b> To the side, the sound from the near edge of the disc has a shorter path than the sound from the far edge. For a disc of width D all parts cancel first at sin θ = 1.22 · λ / D. Here λ is 2.3 mm, so sin θ = 0.28 and θ = 16°. The more wavelengths a source is wide, here 4.4, the narrower is its beam. The same formula gives the beam of a dish antenna and the dark ring round a star in a telescope.<br>
<b>Try</b> <code>set ultrasound.array.frequency 40kHz</code>: only 1.2 λ wide, it has no silent direction and is 75° wide.<br>
<code>demo piston-lobes</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/range-pair.txt"><img src="img/demos/ultrasound-range-pair.png" alt="Short bursts tell near from far"></a><br>
<b>Short bursts tell near from far</b><br>
Two points in tissue, one 1.5 mm behind the other, and a burst of 8 cycles at 3 MHz. In the echo below, there is one lump over both marks: nothing tells that there are two points.<br>
<b>Why</b> The echo of a point is as long as the burst. Range is c · t / 2, because the sound goes there and back, so a burst of N cycles takes up N · λ / 2 of depth: 8 · 0.513 mm / 2 = 2.05 mm. The echo of the second point starts before the first has ended. Only a shorter burst helps, and it needs a transducer with a wider band. A wider array makes the image sharper from side to side, not in depth.<br>
<b>Try</b> <code>set ultrasound.imaging.burst_cycles 2</code>: each echo is 0.75 mm long, and there is a dip of 20 dB between the two.<br>
<code>demo range-pair</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/tilted-plate.txt"><img src="img/demos/ultrasound-tilted-plate.png" alt="A smooth wall hides at an angle"></a><br>
<b>A smooth wall hides at an angle</b><br>
The row of 16 scans a smooth plate, 25 cm long and tilted by 25°, drawn as a blue line. The image shows two spots, one at each end, and nothing between.<br>
<b>Why</b> A surface that is smooth compared with the wavelength, here 8.6 mm, is a mirror. The sound leaves at the angle at which it came, and from a tilted plate that is away from the array. Only an edge sends sound in all directions, so only the two ends answer. An image of echoes shows what sends sound back, not what is there. This is why a scan looks at a crack or a bone from more than one side.<br>
<b>Try</b> <code>set ultrasound.imaging.plate_tilt_deg 0</code>: facing the array, it answers from its middle.<br>
<code>demo tilted-plate</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/total-focus.txt"><img src="img/demos/ultrasound-total-focus.png" alt="One focus is not enough"></a><br>
<b>One focus is not enough</b><br>
A 3 MHz sector scan of small points in tissue. The beam that is sent is focused at 15 mm. The points near that depth are sharp; the deeper ones grow whiskers, and the last is 2.2 mm wide.<br>
<b>Why</b> The delays of a shot are fixed when it leaves, so it is focused at one depth only. The echoes can be stored and focused afterwards for every depth, but where the sent beam is wide, that is only half of the work. In total focus each element sends alone, 64 shots instead of 101, and all elements listen. The computer then adds the stored echoes with the delays of each point of the image, for sending and for listening. So everything is in focus.<br>
<b>Try</b> <code>set ultrasound.imaging.method total-focus</code>: each element sends once and the computer focuses on every point. The whiskers vanish, the last point is 1.6 mm wide.<br>
<code>demo total-focus</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/two-points-merge.txt"><img src="img/demos/ultrasound-two-points-merge.png" alt="Two points, just not resolved"></a><br>
<b>Two points, just not resolved</b><br>
The row of 16 looks at two points, 52 mm apart and half a metre away, marked with rings. The image shows one spot.<br>
<b>Why</b> A beam from a row of length D is about λ · R / D wide at the range R, here 8.6 mm · 516 / 68.6 = 65 mm. Two points that are closer together than this are in the beam at the same time, and their echoes come back as one. Here they are 0.8 of the beam apart. A longer row, a shorter wave or less distance makes the beam narrower. More elements on the same length do not.<br>
<b>Try</b> <code>set ultrasound.imaging.pair_gap 1.2</code>: at 78 mm a valley opens between them, and one can count to two.<br>
<code>demo two-points-merge</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/vortex-hole.txt"><img src="img/demos/ultrasound-vortex-hole.png" alt="More turns, a wider hole"></a><br>
<b>More turns, a wider hole</b><br>
In the picture of the array the phase runs three times round the board. In the plane 60 mm in front of it, top right, there is a ring of sound, 23 mm across, with silence in the middle.<br>
<b>Why</b> On the axis every wave meets another one from the opposite phase, and they cancel exactly. Beside the axis the phase still has to turn three times on the way round. For that, three whole waves must fit on the circle, each at least one wavelength long, so close to the axis there is no room and it stays quiet. More turns need a larger circle: the hole grows. Such a vortex can hold a small bead in its quiet middle and turn it.<br>
<b>Try</b> <code>set ultrasound.drive.turns 1</code>: the ring shrinks to 11 mm and gets 5.5 dB louder.<br>
<code>demo vortex-hole</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/whisper.txt"><img src="img/demos/ultrasound-whisper.png" alt="A whisper from focus to focus"></a><br>
<b>A whisper from focus to focus</b><br>
The lowest element sends a short burst, the highest one listens. They sit in the two foci of an elliptic wall. The signal below has one strong peak, at 75 mm.<br>
<b>Why</b> An ellipse is the curve on which every path from one focus to the wall and on to the other has the same length, here 150 mm. The sound that left in all directions arrives at one moment and adds up. The scale below reads range, c · t / 2, as for an echo that goes there and back, so a path of 150 mm stands at 75 mm. In a hall with an elliptic ceiling, a whisper in one focus is heard in the other.<br>
<b>Try</b> <code>set ultrasound.time.receiver 8</code>: the element in the middle hears only about a tenth of it.<br>
<code>demo whisper</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/wrong-beam-wins.txt"><img src="img/demos/ultrasound-wrong-beam-wins.png" alt="When the wrong beam wins"></a><br>
<b>When the wrong beam wins</b><br>
A board of 8 × 8 parts, 10 mm each, steered to 35°. In the pattern, bottom left, the beam at 35° is not the strongest: one at −16° is 3.2 dB louder.<br>
<b>Why</b> The parts stand d = 10 mm or 1.16 λ apart. Where the path from part to part differs by a whole wavelength, all waves add up again: a grating lobe, at sin θ₂ = sin θ₁ − λ/d = 0.574 − 0.860 = −0.286, just beyond −16°. Every part is loudest straight ahead, and −16° is nearer to that than 35° is. So the copy wins. The cure is a pitch below one wavelength, best λ/2, but parts 10 mm wide cannot stand closer.<br>
<b>Try</b> <code>set ultrasound.array.frequency 20kHz</code>: the wave is twice as long, the pitch is 0.58 λ, and only the wanted beam is left.<br>
<code>demo wrong-beam-wins</code>
</td>
</tr>
</table>

## Acoustics

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/bat16-along-the-board.txt"><img src="img/demos/acoustics-bat16-along-the-board.png" alt="bat16: echoes along the board"></a><br>
<b>bat16: echoes along the board</b><br>
The board bat16 with 16 microphones and three cans, at 20 kHz so that it solves in seconds; the places and heights of the cans are guesses. An echo comes from −20°, almost in the plane of the board. In the upper plot the plain array (blue) also shows false copies of it, the strongest −14.3 dB at 4.4°. The lower plot has the strongest copy for every direction of the echo: typically (the median) −11.0 dB, at worst −4.4 dB.<br>
<b>Why</b> An array finds a direction by adding its microphones with the delays of a plane wave from there. The cans scatter the echo to the microphones from other directions, so the sum also peaks where nothing is: a false copy. At 20 kHz λ = c / f = 17 mm. The cans, 20 mm tall, stand like walls in the way of sound along the board. With nothing around the microphones the copies stay at −30 dB (grey); −11 dB is 28 % of the echo's pressure.<br>
<b>Try</b> <code>set acoustics.array.echoes in-front</code>: the lower plot and the table now count echoes from in front of the board, which run along the walls of the cans. The typical copy is −22.6 dB, the worst −15.0 dB.<br>
<code>demo bat16-along-the-board</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/board-doubles.txt"><img src="img/demos/acoustics-board-doubles.png" alt="A board doubles the sound, almost"></a><br>
<b>A board doubles the sound, almost</b><br>
One microphone in the middle of a bare 60 × 50 mm board at 30 kHz. The lower left plot is its level over direction; 0 dB is the same microphone in open air. An endless plate would give +6.0 dB from everywhere in front (dashed line). The board ripples about that, from +5.1 to +7.3 dB between −60° and 60°. From below the board the level stays under 0 dB.<br>
<b>Why</b> At a rigid wall a wave and its reflection add in step: twice the pressure, 20·log₁₀(2) = 6.0 dB. A real board ends. Its edges send weaker waves of their own back to the microphone, in step with the direct sound from some directions and out of step from others: that is the ripple. Here λ = c / f = 11.4 mm, so the board is 5 λ wide and nearly acts like the endless plate. The smaller it is against λ, the more the edges change.<br>
<b>Try</b> <code>set acoustics.frequency 10kHz</code>, then <code>solve</code>: the board is now less than 2 λ wide. Straight up the level falls from +6.3 to +1.6 dB, and at ±38° it rises to +8.9 dB.<br>
<code>demo board-doubles</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/board-too-small.txt"><img src="img/demos/acoustics-board-too-small.png" alt="A board that the sound overlooks"></a><br>
<b>A board that the sound overlooks</b><br>
One microphone in the middle of a bare 60 × 50 mm board at 1 kHz. The pattern is a ball: the microphone hears all directions alike, as in open air, +0.6 dB at most. The grey lines are an endless plate with its +6.0 dB.<br>
<b>Why</b> A large plate doubles the pressure. At an edge the extra pressure escapes round to the back, which sends a wave of opposite sign to the microphone. At 1 kHz λ = c / f = 34 cm. The 25 to 30 mm to the edges are less than a tenth of that, so the edge wave comes at once and cancels the gain: 2 − 1 = 1, or 0 dB. After half a wavelength of path it comes in step: 2 + 1 = 3, or +9.5 dB.<br>
<b>Try</b> <code>set acoustics.frequency 5kHz</code>, then <code>solve</code>: half a wavelength is now 34 mm, about the way to the edges. Straight up the microphone hears +10.4 dB, more than an endless plate gives.<br>
<code>demo board-too-small</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/bright-spot-behind.txt"><img src="img/demos/acoustics-bright-spot-behind.png" alt="A bright spot behind the board"></a><br>
<b>A bright spot behind the board</b><br>
A microphone in the middle of a round board, 40 mm wide, sends at 40 kHz. You look at it a little from below. Straight down, where the shadow should be deepest, runs a bright beam with dark stripes on both sides. Far away it is +1.8 dB, slightly more than without any board.<br>
<b>Why</b> Sound takes the same way in both directions, so the microphone can be shown as a sender. Its wave reaches every point of the edge at the same moment, after 20 mm, and the edge sends it on to all sides (diffraction). Straight below the middle the whole edge is equally far, so all these waves arrive in step and add. Beside that line the paths differ, and in the dark stripes the waves cancel. Light does the same behind a round disc: Arago's spot.<br>
<b>Try</b> <code>set acoustics.m1.x 8mm</code>, then <code>solve</code>: the edge is no longer equally far everywhere. The strongest beam behind the board now leans 22° to the other side, and straight down only −15.3 dB are left.<br>
<code>demo bright-spot-behind</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/can-distance.txt"><img src="img/demos/acoustics-can-distance.png" alt="Moving the can hardly helps"></a><br>
<b>Moving the can hardly helps</b><br>
False copies that eight microphones show for echoes almost along the board, while a can moves away behind them: from 10 mm (c1.y = 3 mm, right end) to 25 mm (c1.y = −12 mm, left end). The typical copy (blue, the median over all directions of the echo) stays between −9.7 and −12.7 dB.<br>
<b>Why</b> The can scatters the echo, and the array takes the scattered sound for a second echo from elsewhere, a false copy. At 40 kHz λ = c / f = 8.6 mm, so the can is 20 mm = 2.3 λ tall. At such short distances it scatters like a long cylinder, and its wave falls only as 1/√r. From 10 to 25 mm that is 20·log₁₀(√2.5) = 4 dB. The ups and downs come from the phase, which makes a full turn for each wavelength of way.<br>
<b>Try</b> <code>part remove c1</code>, <code>solve</code>, then <code>set acoustics.view array</code>: without the can the typical copy of the plain way is −28.5 dB.<br>
<code>demo can-distance</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/can-shadow.txt"><img src="img/demos/acoustics-can-shadow.png" alt="The shadow of a can"></a><br>
<b>The shadow of a can</b><br>
The microphone m1 sends at 30 kHz beside a can 12.5 mm wide. The near side of the can is bright. Behind it the board lies in shadow, with a dark streak more than 30 dB down. A second streak on the other side is hidden by the can.<br>
<b>Why</b> Sound takes the same way in both directions: where the microphone is loud as a sender, it also hears well. A sharp shadow needs an obstacle many wavelengths wide. Here λ = c / f = 11.4 mm and the can is only 1.1 λ wide, so sound bends round it on both sides (diffraction). Straight behind the can both paths are equally long and the waves add. A little to each side one path is λ/2 = 5.7 mm longer, and they cancel: the dark streaks.<br>
<b>Try</b> <code>set acoustics.slice.plane x-y</code>, then <code>set acoustics.slice.at 10mm</code>: the slice lies flat, 10 mm over the board, and shows the shadow from above with both streaks.<br>
<code>demo can-shadow</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/coarse-is-enough.txt"><img src="img/demos/acoustics-coarse-is-enough.png" alt="Coarse and fine agree far away"></a><br>
<b>Coarse and fine agree far away</b><br>
What a microphone hears at 20 kHz on a 40 mm board, 12 mm from the middle of a can, solved twice. With 992 unknowns it is +8.6 dB straight up and −5.4 dB in the deepest dip. With 1,915, on the screen, both are the same to a tenth of a dB.<br>
<b>Why</b> The solver cuts the surface into triangles and finds the pressure at each corner, one unknown each. Coarse allows edges of λ/4, fine λ/8; here λ = c / f = 17.2 mm. The level far away is a sum over the whole surface, in which the errors of single triangles partly cancel, so it settles before the pressure on the surface does. Solving takes about n³ steps for n unknowns: on a large board twice as many take up to eight times as long. So begin coarse.<br>
<b>Try</b> <code>set acoustics.detail coarse</code>, then <code>solve</code>: the curves do not visibly move.<br>
<code>demo coarse-is-enough</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/eight-send-one-beam.txt"><img src="img/demos/acoustics-eight-send-one-beam.png" alt="Eight small senders, one slanted beam"></a><br>
<b>Eight small senders, one slanted beam</b><br>
Eight openings in a row, each 1 mm wide, 4.29 mm from middle to middle. All send at 40 kHz, each a little later than its neighbour. Close to the board each makes round waves; farther up these join into one straight front that runs towards 30°. Orange is pressure above the mean, blue below.<br>
<b>Why</b> Waves add where they arrive in step. Towards the angle θ the sound of one opening has d·sin θ less path than that of its neighbour, so it must start later by Δt = d·sin θ / c. With d = 4.29 mm, θ = 30° and c = 343 m/s that is 6.25 µs, a quarter of the 25 µs that one wave takes, or 90° of phase. Microphones do the same backwards: delay what each one hears, add it up, and the array listens towards 30°.<br>
<b>Try</b> <code>set acoustics.array.echo_deg -45</code>: the beam swings to the other side at once, without a new solve.<br>
<code>demo eight-send-one-beam</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/half-wave-limit.txt"><img src="img/demos/acoustics-half-wave-limit.png" alt="Too high for the spacing"></a><br>
<b>Too high for the spacing</b><br>
False copies that eight microphones, 4.29 mm apart on a small bare board, show for echoes from in front. Up to 35 kHz even the worst copy (orange) is at −18 dB or lower. At 45 kHz it is as loud as the echo, at 60 kHz the typical one (blue, the median) too.<br>
<b>Why</b> The array knows a direction only by the phase step from one microphone to the next, 360°·d·sin θ / λ. Two directions whose sin θ differs by λ/d give steps a full turn apart, which look the same. As soon as d is more than λ/2, here above 40 kHz, both can lie in front of the array, and it takes one for the other. At 60 kHz λ = 5.7 mm and λ/d = 1.33, so an echo from 30° also shows at −56°, just as loud.<br>
<b>Try</b> <code>set acoustics.study.figure width</code>: the right plot shows why one goes higher all the same. The beam narrows from 22° at 30 kHz to 10.9° at 60 kHz.<br>
<code>demo half-wave-limit</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/low-parts.txt"><img src="img/demos/acoustics-low-parts.png" alt="How tall a part may be"></a><br>
<b>How tall a part may be</b><br>
A block of 20 × 4 mm, 9 mm behind eight microphones, grows from 0.5 to 6.5 mm while echoes come almost along the board at 40 kHz. The typical false copy (blue, the median over all directions of the echo) rises from −28 dB at 0.5 mm to −22 dB at 1.5 mm and −10 dB at 6.5 mm.<br>
<b>Why</b> A step much lower than a wavelength hardly stops sound that runs along the board. Here λ = c / f = 8.6 mm: the block of 0.5 mm is λ/17 high and throws back almost nothing. Near λ/2 = 4.3 mm it is a wall that reflects the echo, and the array shows the reflection as a second echo, a false copy. Beyond that more height changes little. So a part near the microphones should stay below about λ/6, here 1.4 mm.<br>
<b>Try</b> <code>set acoustics.study.figure pointing</code>: from 4.5 mm on some echoes appear about 20° beside their true direction.<br>
<code>demo low-parts</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/mesh.txt"><img src="img/demos/acoustics-mesh.png" alt="What the solver sees"></a><br>
<b>What the solver sees</b><br>
The triangles that were solved at 20 kHz, with 1,345 corners. They are finer along the rim of the board and round the microphone m1. Only surfaces are cut up, none of the air.<br>
<b>Why</b> Once the pressure on all surfaces is known, the pressure anywhere in the air follows from it. So the method, boundary elements, has one unknown for each corner of a triangle and none for the air. A triangle must be small against the wavelength to follow the wave: here λ = c / f = 17.2 mm, and coarse allows edges of λ/4 = 4.3 mm. At the rim and round the microphone the pressure changes over shorter distances, so the triangles are smaller there.<br>
<b>Try</b> <code>set acoustics.detail fine</code>, then <code>solve</code>: edges of λ/8 at most and 2,950 unknowns, and the picture stays nearly the same.<br>
<code>demo mesh</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/slot-resonance.txt"><img src="img/demos/acoustics-slot-resonance.png" alt="Two walls make a microphone louder"></a><br>
<b>Two walls make a microphone louder</b><br>
A microphone on the floor of a slot: walls 4 mm high stand on both sides of it, 6 mm apart, at 20 kHz. Straight up it hears +11.3 dB, 5.3 dB more than an endless plate (dashed) gives. Across the walls there are deep notches near ±50°.<br>
<b>Why</b> On the rigid floor of the slot the air cannot move, so the pressure is highest there, like the voltage at the open end of a transmission line: without loss p(floor) = p(mouth) / cos(2πh/λ), largest at a depth of h = λ/4. Here λ/4 = 4.3 mm and h = 4 mm. The wide mouth sends much of this back out, and 5.6 dB over the bare board remain. From ±50° the paths over both walls and round the edges nearly cancel.<br>
<b>Try</b> <code>part remove b1</code>, <code>part remove b2</code>, then <code>solve</code>: without walls straight up is +5.7 dB, and the notches are gone.<br>
<code>demo slot-resonance</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/three-ways-to-steer.txt"><img src="img/demos/acoustics-three-ways-to-steer.png" alt="One can, three ways to listen"></a><br>
<b>One can, three ways to listen</b><br>
Eight microphones, a can 14 mm behind them, and an echo from 20°, almost in the plane of the board. In the upper plot all three ways find it. Beside it they show false copies, the strongest −11.2 dB for plain (blue), −18.5 dB for calibrated (orange) and −27.3 dB for sharp (green).<br>
<b>Why</b> To look towards θ, plain steering turns the phase of a microphone at place x by 360°·x·sin θ / λ, as for a wave in open air. The can changes the true phases and levels, and what does not fit appears as false copies. Calibrated steering takes the solved patterns of this board and undoes the work of the can. The sharp way, Capon's method, also chooses new weights for every direction, so that sound from all others is held down. Both are only as good as the drawing.<br>
<b>Try</b> <code>set acoustics.array.echoes in-front</code>: for echoes from in front the typical copy (the median) of the plain way falls from −10.4 to −14.9 dB.<br>
<code>demo three-ways-to-steer</code>
</td>
</tr>
</table>
