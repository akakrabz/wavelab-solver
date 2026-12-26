# Demos

<!-- Made by scripts/demos-doc.py from the files in demos/. -->

122 ready scenes, one picture each. Click a picture for its commands.

- In the window: **Demos**, beside the File menu. The lines above the scene say what to see and what to try;
  **Next** and **Back** walk through all of them, **End demos** brings back what was open before.
- In the console: `demo` lists them, `demo NAME` opens one, `demo next`, `demo random`, `demo end`.
- From the start: `wavelab-solver --demo NAME`.

[Smith chart](#smith-chart) (15) · [Waves in media](#waves-in-media) (14) · [Transmission line](#transmission-line) (18) · [Antennas](#antennas) (21) · [Field 3-D](#field-3-d) (15) · [Ultrasound](#ultrasound) (26) · [Acoustics](#acoustics) (13)

## Smith chart

<table>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/broken-cable-looks-matched.txt"><img src="img/demos/smith-broken-cable-looks-matched.png" alt="The antenna is gone, the SWR good"></a><br>
<b>The antenna is gone, the SWR good</b><br>
The antenna has broken off, so the far end is a pure capacitor with SWR ∞, but the wave loses 10 dB on the way there and 10 dB on the way back. It spirals inward 10 turns in 5 λ, and the meter shows SWR 1.22: a long lossy cable makes any antenna look good.<br>
<b>Try</b> <code>set construction.loss_db 20</code> shrinks the spiral to |Γ| = 0.01, SWR 1.02, inside the blue circle of the 10 dB cable.<br>
<code>demo broken-cable-looks-matched</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/cable-curls-the-curve.txt"><img src="img/demos/smith-cable-curls-the-curve.png" alt="Three metres of cable curl the curve"></a><br>
<b>Three metres of cable curl the curve</b><br>
Grey is a dipole for 146 MHz, blue the same antenna through 3 m of 50 Ω cable (velocity factor 0.66). From 130 to 162 MHz the cable grows by 0.49 λ and winds the curve up by almost a full turn, so take it out of the measurement before you trim the antenna.<br>
<b>Try</b> <code>set selected 25</code> draws the circle of the blue bead at 138 MHz, and the grey one of 138 MHz lies on it too: a cable without loss turns every point but changes no SWR.<br>
<code>demo cable-curls-the-curve</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/dipole-sweep.txt"><img src="img/demos/smith-dipole-sweep.png" alt="A dipole swept through its resonance"></a><br>
<b>A dipole swept through its resonance</b><br>
A 97.7 cm dipole of 6 mm wire, one bead every 2 MHz: a capacitor below 146 MHz (lower half), a coil above, and 63 Ω without reactance in between. On 50 Ω the SWR stays under 2 from 139.4 to 152.4 MHz.<br>
<b>Try</b> <code>set z0 75</code> moves the curve to the left, because its points are loads in ohms, and the band grows to 138.7–155.3 MHz.<br>
<code>demo dipole-sweep</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/double-stub-blind-spot.txt"><img src="img/demos/smith-double-stub-blind-spot.png" alt="The blind spot of a double stub"></a><br>
<b>The blind spot of a double stub</b><br>
Two shorted stubs of λ/8, set λ/8 apart, match 12.5 − j37.5 Ω: stub 1 moves it to the grey ring, the line turns that ring onto g = 1, and stub 2 goes to the centre. The circles of the red field, g &gt; 2, never meet the grey ring, so no load in there can be matched.<br>
<b>Try</b> <code>set points.159.impedance [15, 10]</code> puts the load into the red field, at g = 2.31, where stub 1 can only push it round inside.<br>
<code>demo double-stub-blind-spot</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/four-parts-four-ways.txt"><img src="img/demos/smith-four-parts-four-ways.png" alt="Four parts, four ways to move"></a><br>
<b>Four parts, four ways to move</b><br>
One part added to 25 + j25 Ω: in series (25 Ω) it moves the point along a circle of constant r, a coil clockwise and a capacitor back. In parallel (50 Ω) it moves along a circle of constant g, a capacitor clockwise and a coil back, and here the capacitor ends exactly at 50 Ω.<br>
<b>Try</b> <code>set show.impedance_grid off</code> leaves the orange admittance grid, where both parallel parts run on one circle, g = 1.<br>
<code>demo four-parts-four-ways</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/l-match.txt"><img src="img/demos/smith-l-match.png" alt="Two parts match 10 Ω to 50"></a><br>
<b>Two parts match 10 Ω to 50</b><br>
At 2.4 GHz a series part moves 10 Ω along r = 0.2 to the circle g = 1, and a part in parallel moves it on to 50 Ω. Over the top it is a coil, then a capacitor (a low-pass), underneath the other way round (a high-pass).<br>
<b>Try</b> <code>set construction.kind quarter-wave</code> shows the way without parts, one λ/4 section of 22.36 Ω.<br>
<code>demo l-match</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/loop-widens-band.txt"><img src="img/demos/smith-loop-widens-band.png" alt="A loop widens the antenna&#x27;s band"></a><br>
<b>A loop widens the antenna's band</b><br>
Red is an antenna of 30 Ω at 2.45 GHz with Q = 10, one bead every 10 MHz, under SWR 2 for 153 MHz. Green has 7.5 pF and 0.563 nH in parallel, resonant at 2.45 GHz too, whose reactance ties the curve into a knot inside the circle: 370 MHz.<br>
<b>Try</b> <code>set z0 35</code> matches the middle of the band better, SWR 1.17 instead of 1.67, but the band shrinks to 278 MHz: the widest band wants a mismatch in the middle.<br>
<code>demo loop-widens-band</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/quarter-wave-two-places.txt"><img src="img/demos/smith-quarter-wave-two-places.png" alt="Two places for a quarter-wave section"></a><br>
<b>Two places for a quarter-wave section</b><br>
A λ/4 section matches only a pure resistance, so first go along the 50 Ω line (yellow) to the real axis: 150 Ω after λ/8, 16.7 Ω after 3λ/8. There a section of 86.6 Ω (blue) or 28.9 Ω (green) leads to 50 Ω, each on a circle that is not round the chart's centre.<br>
<b>Try</b> <code>set construction.kind quarter-wave</code> lets the app work out the first way: z = 3.00, section 86.60 Ω.<br>
<code>demo quarter-wave-two-places</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/short-becomes-open.txt"><img src="img/demos/smith-short-becomes-open.png" alt="A quarter wave turns short into open"></a><br>
<b>A quarter wave turns short into open</b><br>
A quarter wavelength is half a turn on the chart, so behind it the generator sees the short as an open circuit. On the way there it sees a coil: j20.7 Ω after λ/16, j50 Ω after λ/8, j121 Ω after 3λ/16.<br>
<b>Try</b> <code>set construction.distance_wl 0.375</code> goes past the open end, where the same short is a capacitor of −j50 Ω (z = −j1).<br>
<code>demo short-becomes-open</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/six-loads-one-swr.txt"><img src="img/demos/smith-six-loads-one-swr.png" alt="Six loads, one SWR"></a><br>
<b>Six loads, one SWR</b><br>
25 Ω, 100 Ω and four loads with a reactance all reflect a third of the voltage: SWR 2, one circle round the centre. An SWR meter cannot tell them apart; that takes the angle of Γ, and so a network analyser.<br>
<b>Try</b> <code>set z0 75</code> spreads the same six loads from SWR 1.33 (100 Ω) to SWR 3 (25 Ω).<br>
<code>demo six-loads-one-swr</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/slotted-line-load.txt"><img src="img/demos/smith-slotted-line-load.png" alt="Find the load from a voltage minimum"></a><br>
<b>Find the load from a voltage minimum</b><br>
Exam classic: SWR 3 on a 50 Ω line and the first voltage minimum 0.15 λ from the load. At a minimum z = 1/3, and from that point 0.15 λ toward the load, counterclockwise, is the load itself: 39.9 − j50.5 Ω.<br>
<b>Try</b> <code>set construction.distance_wl 0.15</code> makes the classic mistake, the wrong way round: +j1.01 instead of −j1.01, a coil instead of a capacitor.<br>
<code>demo slotted-line-load</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/stub-bandwidth.txt"><img src="img/demos/smith-stub-bandwidth.png" alt="Two stub matches, two bandwidths"></a><br>
<b>Two stub matches, two bandwidths</b><br>
Both stubs match a load of 100 + j50 Ω exactly at f₀, in the centre, and drift away from it in beads of 2.5 %. The green one (λ/8 long, 0.199 λ from the load) stays under SWR 2 from 0.84 to 1.24 f₀, the red one (3λ/8 long, 0.375 λ away) only from 0.89 to 1.07 f₀: more line, less bandwidth.<br>
<b>Try</b> <code>set compass_circles [0.2]</code> draws SWR 1.5, where the green match still holds over 22 % of the frequency and the red one over 10 %.<br>
<code>demo stub-bandwidth</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/transducer-loop.txt"><img src="img/demos/smith-transducer-loop.png" alt="A 40 kHz transducer draws a loop"></a><br>
<b>A 40 kHz transducer draws a loop</b><br>
Model of an ultrasonic speaker, 500 Ω, 86 mH and 0.18 nF in series beside its own 2.4 nF, one bead every 100 Hz on a 500 Ω chart. Red: the 2.4 nF pull the loop down, to 458 − j138 Ω at 40 kHz; green: a coil of 6.6 mH in parallel takes them away, and 40 kHz lands in the centre.<br>
<b>Try</b> <code>set z0 50</code> shows why 50 Ω equipment is no use here: both loops hang at the open end, and even with the coil the SWR at 40 kHz is 10.<br>
<code>demo transducer-loop</code>
</td>
<td width="50%" valign="top">
<a href="../demos/smith/two-quarter-waves.txt"><img src="img/demos/smith-two-quarter-waves.png" alt="Two quarter waves beat one"></a><br>
<b>Two quarter waves beat one</b><br>
200 Ω matched to 50 Ω, one bead per 2.5 % of frequency: one λ/4 section of 100 Ω runs straight through the centre and stays under SWR 1.5 over 35 % of the frequency. Two sections, 70.7 Ω and 141.4 Ω, stop and turn there, and hold it over 70 %.<br>
<b>Try</b> <code>set compass_circles [0.0909]</code> draws SWR 1.2, and there it is 45 % against 16 %.<br>
<code>demo two-quarter-waves</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/smith/wrong-cable-circle.txt"><img src="img/demos/smith-wrong-cable-circle.png" alt="The wrong cable turns 50 into 112"></a><br>
<b>The wrong cable turns 50 into 112</b><br>
A perfect 50 Ω load behind 75 Ω TV cable of growing length, on a 50 Ω chart: the way is a circle beside the centre, 112.5 Ω and SWR 2.25 after λ/4, and 50 Ω again after λ/2. If the SWR changes with the length of the cable, cable and meter have different Z₀.<br>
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
At 60 Hz a wave in copper is 53.6 mm long, against 5000 km in air, so it moves at 3.2 m/s, the pace of a jogger, and its group twice as fast, as in every good conductor. The skin depth is 8.5 mm, so the middle of a thick busbar carries little current.<br>
<b>Try</b> <code>set frequency 6kHz</code> is 100 times the frequency: 10 times the speed, 32 m/s, and a tenth of the depth, 0.85 mm.<br>
<code>demo copper-crawl</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/fr4-backplane.txt"><img src="img/demos/waves-fr4-backplane.png" alt="20 inches of FR-4 at 10 GHz"></a><br>
<b>20 inches of FR-4 at 10 GHz</b><br>
A tan δ of 0.02 looks small, but 35 wavelengths add up: 0.96 dB per inch, so after 20 inches 11 % of the field is left, 19 dB down. The copper has not lost anything yet.<br>
<b>Try</b> <code>set medium.eps_r 3.66</code> and then <code>set medium.conductivity 0.00753</code> is an RF laminate with tan δ = 0.0037: 6.4 dB/m instead of 37.7.<br>
<code>demo fr4-backplane</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/ground-radar.txt"><img src="img/demos/waves-ground-radar.png" alt="Ground radar: a pulse 1.15 m down"></a><br>
<b>Ground radar: a pulse 1.15 m down</b><br>
A 400 MHz burst in damp soil (εr = 9) runs at c/3, 10 ns per metre, and has 49 % of its height left after 1.15 m; dashed is the same burst without loss. An echo from there has the same way home.<br>
<b>Try</b> <code>set medium.conductivity 0.1</code> makes it wet clay: δ falls from 1.6 m to 16 cm, 53 dB per metre each way, and the radar is blind.<br>
<code>demo ground-radar</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/induction-hob.txt"><img src="img/demos/waves-induction-hob.png" alt="Why an induction hob wants steel"></a><br>
<b>Why an induction hob wants steel</b><br>
The field of a 25 kHz hob in a steel pan (μr = 100) falls to 37 % within 0.25 mm, with H a full 45° behind E and η = 3.51 mΩ. For the same coil current the heat goes with η, and copper has only 0.058 mΩ: 60 times less heat.<br>
<b>Try</b> <code>set medium.mu_r 1</code> and then <code>set medium.conductivity 5.8e7</code> is the copper pan: δ hardly changes, 0.42 mm, but η drops to 58 µΩ.<br>
<code>demo induction-hob</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/invisible-wall.txt"><img src="img/demos/waves-invisible-wall.png" alt="A wall that no wave can see"></a><br>
<b>A wall that no wave can see</b><br>
The wall has εr = 4 and also μr = 4: the wave inside is four times slower and shorter, yet the reflected wave (pink) is zero. η = √(μ/ε) is still 377 Ω, and only η decides about reflection.<br>
<b>Try</b> <code>set medium.mu_r 1</code> makes it plain glass: η halves, 11 % of the power bounces and the SWR in front is 2.<br>
<code>demo invisible-wall</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/microwave-steak.txt"><img src="img/demos/waves-microwave-steak.png" alt="The middle of the steak stays cold"></a><br>
<b>The middle of the steak stays cold</b><br>
2.45 GHz in muscle (εr = 52.7, σ = 1.74 S/m): the field falls to 37 % within 22 mm, and half of the power is gone after only 7.7 mm. What lies deeper has to wait for heat from outside.<br>
<b>Try</b> <code>set medium.eps_r 3.2</code> and then <code>set medium.conductivity 0.0004</code> freezes the steak: δ is now 24 m, ice hardly heats, and so defrosting takes breaks.<br>
<code>demo microwave-steak</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/mystery-wall.txt"><img src="img/demos/waves-mystery-wall.png" alt="What is the wall? SWR 3 tells"></a><br>
<b>What is the wall? SWR 3 tells</b><br>
An exam problem backwards: in the air the SWR is 3 and E has its minimum right at the wall. A minimum there means η₂ = η₁/3, so εr = 9 (with μr = 1), and the reflected wave has half the height and a quarter of the power.<br>
<b>Try</b> <code>set medium.eps_r 1</code> and then <code>set medium.mu_r 9</code> gives SWR 3 again, but with the maximum at the wall: the SWR alone does not tell.<br>
<code>demo mystery-wall</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/one-ounce-copper.txt"><img src="img/demos/waves-one-ounce-copper.png" alt="1 oz copper is one skin deep"></a><br>
<b>1 oz copper is one skin deep</b><br>
The plot is 70 µm wide, a foil of 2 oz copper: at 3.57 MHz the skin depth is 35 µm, just the first ounce, and 13.5 % of the field reaches the far side. Below this frequency thicker copper helps, above it hardly.<br>
<b>Try</b> <code>set frequency 57MHz</code> is 16 times the frequency and a quarter of the depth, 8.8 µm: even behind 1 oz only 2 % of the field is left.<br>
<code>demo one-ounce-copper</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/out-of-water.txt"><img src="img/demos/waves-out-of-water.png" alt="More field outside, yet less power"></a><br>
<b>More field outside, yet less power</b><br>
A wave leaves water (εr = 80) for air, and E grows to 1.80 times the incoming field, with its maximum at the surface. Still only 36 % of the power gets out, because H falls to 0.20 and power needs both.<br>
<b>Try</b> <code>set medium_1.eps_r 1</code> and then <code>set medium.eps_r 80</code> turns the way round: the same 36 % cross, but now E falls to 0.20 and has its minimum at the surface.<br>
<code>demo out-of-water</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/silicon-loss-tangent.txt"><img src="img/demos/waves-silicon-loss-tangent.png" alt="Silicon at 15 GHz: metal or insulator?"></a><br>
<b>Silicon at 15 GHz: metal or insulator?</b><br>
Neither: in silicon of 10 Ω·cm the conduction current equals the displacement current at 15.4 GHz, σ/ωε = 1. Every material looks like this at that point: H 22.5° behind E and 22.6 dB lost per wavelength.<br>
<b>Try</b> <code>set frequency 1GHz</code> makes it nearly a metal, σ/ωε = 15, and <code>set frequency 100GHz</code> a dielectric, 0.15.<br>
<code>demo silicon-loss-tangent</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/skin-60ghz.txt"><img src="img/demos/waves-skin-60ghz.png" alt="60 GHz stops in your skin"></a><br>
<b>60 GHz stops in your skin</b><br>
Skin at 60 GHz (εr = 7.98, σ = 36.4 S/m) sends 38 % of the power back, and what gets in fades with δ = 0.48 mm. Within 1.1 mm 99 % of that is heat, so a hand in the way ends the link.<br>
<b>Try</b> <code>set frequency 28GHz</code>, <code>set medium.eps_r 16.55</code> and <code>set medium.conductivity 25.8</code> is the same skin at 28 GHz: twice as deep, 0.92 mm, and still only skin.<br>
<code>demo skin-60ghz</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/speed-of-light-kitchen.txt"><img src="img/demos/waves-speed-of-light-kitchen.png" alt="Measure light with a chocolate bar"></a><br>
<b>Measure light with a chocolate bar</b><br>
2.45 GHz in front of the metal wall of an oven: E is zero at the wall and every 61.2 mm, half a wavelength, and H (orange) is strongest right there. A chocolate bar that stays still melts only between the zeros, and c = 2 × 61.2 mm × 2.45 GHz = 3.00 × 10⁸ m/s.<br>
<b>Try</b> <code>set medium.conductivity 0</code> and then <code>set medium.eps_r 9</code> puts a wall of glass there: the minima stay in place, but E only falls to half.<br>
<code>demo speed-of-light-kitchen</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/waves/submarine.txt"><img src="img/demos/waves-submarine.png" alt="Radio for a submarine: 20 kHz"></a><br>
<b>Radio for a submarine: 20 kHz</b><br>
The wave is 15 km long in the air (left, in km) and 11 m in the sea (right, in m), and the surface throws back all but 0.15 % of its power. What gets in is nearly all H and loses 4.9 dB per metre, so such stations need a megawatt.<br>
<b>Try</b> <code>set frequency 1MHz</code> shrinks δ from 1.8 m to 0.25 m: a metre now costs 34.5 dB, and no submarine hears AM radio.<br>
<code>demo submarine</code>
</td>
<td width="50%" valign="top">
<a href="../demos/waves/wifi-through-concrete.txt"><img src="img/demos/waves-wifi-through-concrete.png" alt="Wi-Fi meets 20 cm of concrete"></a><br>
<b>Wi-Fi meets 20 cm of concrete</b><br>
5.5 GHz goes into a concrete wall (εr = 5.24, σ = 0.175 S/m), and 84 % of the power gets through the surface. The way through costs the rest: 125 dB/m, so 25 dB after 20 cm, where the picture ends.<br>
<b>Try</b> <code>set frequency 2.45GHz</code> and then <code>set medium.conductivity 0.093</code> is the old band: 66 dB/m, only 13 dB for the same wall.<br>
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
A capacitor of −j50 Ω reflects everything, like an open end, but the first voltage minimum is 0.125 λ from the end and not 0.25 λ: the pattern of an open line that is λ/8 longer. That is why a plate on top of a short antenna replaces a piece of wire.<br>
<b>Try</b> <code>set load_x 50</code> puts a coil there and the first minimum at 0.375 λ, as if the line went on for λ/8 to a short.<br>
<code>demo capacitor-longer-line</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/end-resistor.txt"><img src="img/demos/line-end-resistor.png" alt="End resistor: clean everywhere, but 51 mA"></a><br>
<b>End resistor: clean everywhere, but 51 mA</b><br>
A driver of 15 Ω with 50 Ω at the end of the line: one edge, no echo, and every gate along the line sees it clean. The price is a level of only 2.54 V, and 50.8 mA for as long as the output is high.<br>
<b>Try</b> <code>set transient_load_r 100</code> needs only 28.7 mA, but the edge overshoots to 3.38 V before it settles at 2.87 V.<br>
<code>demo end-resistor</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/half-step-in-the-middle.txt"><img src="img/demos/line-half-step-in-the-middle.png" alt="The series resistor and its trap"></a><br>
<b>The series resistor and its trap</b><br>
Driver 15 Ω plus 35 Ω in series make 50 Ω: half a step, 1.65 V, runs out, doubles at the open end to a clean 3.3 V and dies in the resistor. But a second gate halfway (yellow) waits at 1.65 V for a whole T, right at the switching level.<br>
<b>Try</b> <code>set probe 0.1</code> moves that gate close to the driver, where the half level lasts 1.8 T.<br>
<code>demo half-step-in-the-middle</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/half-wave-is-invisible.txt"><img src="img/demos/line-half-wave-is-invisible.png" alt="A half-wave line hides its own Z₀"></a><br>
<b>A half-wave line hides its own Z₀</b><br>
50 Ω at both ends and 300 Ω cable between them, half a wavelength long: the generator sees 50 Ω again, and all the power arrives. The cable pays for it with SWR 6 and 3 V in the middle, where a 50 Ω cable has 0.5 V.<br>
<b>Try</b> <code>set length_wl 0.475</code> lowers the frequency by 5 %: Z in becomes 51.2 − j46.2 Ω and only 82.8 % of the power arrives.<br>
<code>demo half-wave-is-invisible</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/hundred-watts-swr-4.txt"><img src="img/demos/line-hundred-watts-swr-4.png" alt="100 W at SWR 4: double voltage"></a><br>
<b>100 W at SWR 4: double voltage</b><br>
100 W into 200 Ω through a 50 Ω cable: 200 V at every voltage maximum and 4 A a quarter wave away, where a matched cable has 100 V and 2 A (peak). So 100 W at SWR 4 need a cable that can take 400 W.<br>
<b>Try</b> <code>set load_r 12.5</code> is also SWR 4 and 100 W, but now the 4 A are at the load and the 200 V λ/4 before it.<br>
<code>demo hundred-watts-swr-4</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/long-lossy-line.txt"><img src="img/demos/line-long-lossy-line.png" alt="Long lossy lines always look matched"></a><br>
<b>Long lossy lines always look matched</b><br>
Near the open end R and X swing off the scale, but farther back the echo has lost more and the swing dies out: after 3 λ and 12 dB (one way) the generator sees 56.7 Ω. A long cheap cable matches anything, by burning the power.<br>
<b>Try</b> <code>set load short</code> puts the opposite at the end, and the generator still sees 44.1 Ω.<br>
<code>demo long-lossy-line</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/match-at-three-f.txt"><img src="img/demos/line-match-at-three-f.png" alt="A quarter-wave match works at 3f too"></a><br>
<b>A quarter-wave match works at 3f too</b><br>
A 100 Ω section matches 200 Ω to 50 Ω where it is λ/4 long. Here it is the same piece at three times the frequency, 3λ/4 long: Z in is 50 Ω again and 100 % arrive.<br>
<b>Try</b> <code>set length_wl 0.5</code> is twice the frequency, where a half wave only repeats the load: Z in = 200 Ω, 64 % arrive.<br>
<code>demo match-at-three-f</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/one-volt-in-fifty-out.txt"><img src="img/demos/line-one-volt-in-fifty-out.png" alt="One volt in, fifty volts out"></a><br>
<b>One volt in, fifty volts out</b><br>
An open λ/4 line looks like a short to this 1 Ω generator, so 1 A flows in, and at the open end it has become 1 A × 50 Ω = 50 V. This is resonance, the way a Tesla coil gets its sparks, with a gain of Z₀ / Rg.<br>
<b>Try</b> <code>set length_wl 0.24</code> is 4 % off resonance, and only 15.2 V are left.<br>
<code>demo one-volt-in-fifty-out</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/pulse-that-never-dies.txt"><img src="img/demos/line-pulse-that-never-dies.png" alt="A pulse that never dies"></a><br>
<b>A pulse that never dies</b><br>
A source of 0 Ω (Γ = −1) and an open end (Γ = +1) lose nothing, so the pulse runs for ever. It turns over at the source and not at the open end, and is the same again only after two round trips, 4T: a line resonates first where it is λ/4 long.<br>
<b>Try</b> <code>set transient_generator_r 10</code> lets each visit at the source keep only two thirds, Γ = −0.667.<br>
<code>demo pulse-that-never-dies</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/ringing-logic-edge.txt"><img src="img/demos/line-ringing-logic-edge.png" alt="3.3 V logic that reaches 5 V"></a><br>
<b>3.3 V logic that reaches 5 V</b><br>
A strong driver (15 Ω) switches a 15 cm trace of 50 Ω that ends at a gate, so nearly open. The first wave of 2.54 V doubles there to 5.08 V, the next echo pulls it down to 2.34 V, and it takes a dozen nanoseconds (T = 1 ns) to calm down.<br>
<b>Try</b> <code>set transient_generator_r 50</code> adds 35 Ω in series with the driver, and the first edge ends at 3.3 V and stays.<br>
<code>demo ringing-logic-edge</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/short-makes-pulse.txt"><img src="img/demos/line-short-makes-pulse.png" alt="A short turns steps into pulses"></a><br>
<b>A short turns steps into pulses</b><br>
A step of 10 V from 50 Ω into 1 m of shorted cable: for 2T the input has 5 V, as if the line were endless, then the echo of −5 V cancels it. What is left is a clean pulse of 10.1 ns, made by nothing but cable, as in radar and particle physics.<br>
<b>Try</b> <code>set transient_length 0.5</code> halves the cable, so T = 2.53 ns and the pulse lasts 5.05 ns.<br>
<code>demo short-makes-pulse</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/short-that-is-not-there.txt"><img src="img/demos/line-short-that-is-not-there.png" alt="A short circuit that draws no current"></a><br>
<b>A short circuit that draws no current</b><br>
A line shorted at λ/4 has an infinite Z in: 1 V at its input and no current from the generator, yet 20 mA in the short, because the stored wave keeps swinging. Such a stub can carry an antenna, grounded for lightning and invisible for the signal.<br>
<b>Try</b> <code>set length_wl 0.2</code> lowers the frequency by 20 %, and the stub is a coil of j154 Ω that draws 6.2 mA.<br>
<code>demo short-that-is-not-there</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/shorted-line-is-a-coil.txt"><img src="img/demos/line-shorted-line-is-a-coil.png" alt="A shorted line climbs like a coil"></a><br>
<b>A shorted line climbs like a coil</b><br>
Through 5 Ω into a short the current cannot jump to 1 V / 5 Ω = 200 mA, it climbs there in steps of 2T. The stairs follow a coil of L = Z₀·T = 758 nH with L / Rg = 10 T.<br>
<b>Try</b> <code>set transient_generator_r 10</code> climbs twice as fast, and only to 100 mA, as L / R says.<br>
<code>demo shorted-line-is-a-coil</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/slotted-line.txt"><img src="img/demos/line-slotted-line.png" alt="Measure a load without touching it"></a><br>
<b>Measure a load without touching it</b><br>
The old slotted line: move a probe along and note V max = 750 mV and V min = 250 mV, so SWR 3, with the first minimum 0.150 λ from the load, where Z is a pure 50 / 3 = 16.7 Ω. That is enough to know the load, 39.9 − j50.5 Ω; the Smith chart demo slotted-line-load shows how.<br>
<b>Try</b> <code>set load_x 50.54</code> keeps the SWR and moves the first minimum to 0.350 λ: SWR alone does not know the sign of X.<br>
<code>demo slotted-line</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/swr-5-no-loss.txt"><img src="img/demos/line-swr-5-no-loss.png" alt="SWR 5, and all the power arrives"></a><br>
<b>SWR 5, and all the power arrives</b><br>
10 Ω on a 50 Ω line is SWR 5, and 44 % of the forward power comes back. But 3λ/4 of line turn 10 Ω into the 250 Ω of this generator, the returned wave goes out again, and 100 % arrive: a high SWR alone loses nothing.<br>
<b>Try</b> <code>set loss_db 1</code> brings the loss: 58.6 % arrive, where a matched line with 1 dB would bring 79.4 %.<br>
<code>demo swr-5-no-loss</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/tdr-wet-joint.txt"><img src="img/demos/line-tdr-wet-joint.png" alt="TDR: find the wet joint"></a><br>
<b>TDR: find the wet joint</b><br>
A step of 1 V from 50 Ω into 50 Ω cable holds 0.5 V until the echo is back after 2T = 374 ns, which puts the fault at 0.66 c × 374 ns / 2 = 37 m. The fall to 0.333 V says what it is: Γ = −0.167 / 0.5 = −1/3, so 25 Ω, a joint full of water.<br>
<b>Try</b> <code>set transient_load_open on</code> cuts the cable at the same place, and the echo goes up instead, to 1 V.<br>
<code>demo tdr-wet-joint</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/line/tenth-of-a-wave.txt"><img src="img/demos/line-tenth-of-a-wave.png" alt="λ/10 is not short"></a><br>
<b>λ/10 is not short</b><br>
A 15 cm trace at 100 MHz on a board (velocity factor 0.5) is λ/10 long: the driver holds 1 V at one end, and the open end has 1 V / cos 36° = 1.24 V. A wire is a plain wire only below about λ/20.<br>
<b>Try</b> <code>set length_wl 0.05</code> makes it λ/20, and the far end is only 5 % high, 1.05 V.<br>
<code>demo tenth-of-a-wave</code>
</td>
<td width="50%" valign="top">
<a href="../demos/line/wrong-cable-step.txt"><img src="img/demos/line-wrong-cable-step.png" alt="75 Ω cable between 50 Ω boxes"></a><br>
<b>75 Ω cable between 50 Ω boxes</b><br>
Both boxes are right, the cable is not: the step starts at 0.6 V, the load first gets 0.48 V, and after three trips everything is within 1 % of the 0.5 V that DC asks for. Both ends reflect only −0.2, so the second echo has 0.2² = 4 %.<br>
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
Two short masts at 1 MHz, 75 m apart, the second one 102° behind. At 150° and 210° their waves arrive exactly 180° apart, so two nulls point at the stations that must not be disturbed, and the town in front keeps its signal.<br>
<b>Try</b> <code>set phase_deg -90</code> joins both nulls into one at 180°: the cardioid.<br>
<code>demo am-towers</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/beam-squint.txt"><img src="img/demos/antennas-beam-squint.png" alt="Beam squint: 20 % up, 5° off"></a><br>
<b>Beam squint: 20 % up, 5° off</b><br>
A row for 10 GHz, 15 mm between elements and 90° per step, beams 30.0° off broadside; at 12 GHz the same phases send it to 24.6°. Where the beam should be (yellow line) it is now 12.6 dB down.<br>
<b>Try</b> <code>set spacing_wl 0.5</code> is the same board at 10 GHz: the beam is back at 60° from the row.<br>
<code>demo beam-squint</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/binomial-trap.txt"><img src="img/demos/antennas-binomial-trap.png" alt="Binomial: no side lobes, if λ/2 apart"></a><br>
<b>Binomial: no side lobes, if λ/2 apart</b><br>
Binomial weights promise a pattern without side lobes, and at a spacing of 1 λ that is still true. But two more beams, as strong as the wanted ones, leave along the row: grating lobes do not care about weights.<br>
<b>Try</b> <code>set spacing_wl 0.5</code> leaves one clean beam to each side, 22.9° wide; <code>set taper uniform</code> makes it 12.8° and 2.2 dB stronger, but with side lobes at -12.8 dB.<br>
<code>demo binomial-trap</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/both-ends.txt"><img src="img/demos/antennas-both-ends.png" alt="λ/2 apart, a row fires both ways"></a><br>
<b>λ/2 apart, a row fires both ways</b><br>
Eight sources λ/2 apart, 180° from one to the next, are meant to beam along +x. But 180° forward is also 180° backward, so a second beam as strong leaves the other end: end-fire needs less than λ/2.<br>
<b>Try</b> <code>set spacing_wl 0.4</code> and then <code>set steer_deg 0</code> leaves only one end, and the gain rises from 9.0 to 10.9 dBi.<br>
<code>demo both-ends</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/dipole-five-quarter.txt"><img src="img/demos/antennas-dipole-five-quarter.png" alt="1.25 λ: most gain straight ahead"></a><br>
<b>1.25 λ: most gain straight ahead</b><br>
Make a dipole longer and its flat ring gets stronger, up to about 1.25 λ: 5.16 dBi, 3.0 dB more than the half-wave dipole. The price is a pair of small lobes, 10.3 dB down at 31° from the wire.<br>
<b>Try</b> <code>set length_wl 1.5</code> goes too far: the small lobes take over, the best direction jumps to 43° from the wire and the gain falls to 3.5 dBi.<br>
<code>demo dipole-five-quarter</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/dipole-two-lambda.txt"><img src="img/demos/antennas-dipole-two-lambda.png" alt="Two λ long: nothing goes broadside"></a><br>
<b>Two λ long: nothing goes broadside</b><br>
The four half waves of current on a 2 λ dipole point up, down, down, up, so straight ahead they cancel. The power leaves in two cones at 57° from the wire, with 4.03 dBi.<br>
<b>Try</b> <code>set length_wl 1</code> gives a single ring at 90° with 3.82 dBi, and is as hard to feed: both lengths have no current at the feed point.<br>
<code>demo dipole-two-lambda</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/end-fire.txt"><img src="img/demos/antennas-end-fire.png" alt="End-fire: ten sources push one wave"></a><br>
<b>End-fire: ten sources push one wave</b><br>
Ten sources λ/4 apart, each 90° behind the one before, which is just the delay of the passing wave: to the right all ten add up, to the left they cancel. D = 4Nd/λ = 10, so 10 dBi.<br>
<b>Try</b> <code>set phase_deg 90</code> turns the wave round, and it leaves to the left.<br>
<code>demo end-fire</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/four-leaf-clover.txt"><img src="img/demos/antennas-four-leaf-clover.png" alt="Exam: d = λ, opposite phases"></a><br>
<b>Exam: d = λ, opposite phases</b><br>
Two dipoles 1 λ apart, one driven the other way round, cancel broadside, and also along the row, because 360° of path keeps them opposite. At 60° the path adds the missing 180°: four equal lobes.<br>
<b>Try</b> <code>set phase_deg 0</code> turns the lobes into nulls, and the beams now lie broadside and along the row.<br>
<code>demo four-leaf-clover</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/fox-hunt.txt"><img src="img/demos/antennas-fox-hunt.png" alt="Fox hunt: aim with the null"></a><br>
<b>Fox hunt: aim with the null</b><br>
Two dipoles 0.1 λ apart in antiphase have a beam 91° wide, useless for a bearing. The null at 90° is sharp: 2° beside it (yellow) the signal is still 29 dB down.<br>
<b>Try</b> <code>set phase_deg 170</code> is one cable 10° too short: the null swings from 90° to 74°, and your bearing is 16° wrong.<br>
<code>demo fox-hunt</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/hansen-woodyard.txt"><img src="img/demos/antennas-hansen-woodyard.png" alt="Hansen and Woodyard: 2.5 dB for nothing?"></a><br>
<b>Hansen and Woodyard: 2.5 dB for nothing?</b><br>
The same ten end-fire sources with 108° per step instead of 90° never add up fully, yet the beam shrinks from 69° to 39° and the gain rises from 10 to 12.5 dBi. The bill is the side lobes: -9.1 dB instead of -13.<br>
<b>Try</b> <code>set phase_deg -120</code> is too much of a good thing: the lobe at 41° beats the beam and the gain falls to 6.7 dBi.<br>
<code>demo hansen-woodyard</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-200-ohm.txt"><img src="img/demos/antennas-j-pole-200-ohm.png" alt="J-pole: a higher tap, more ohms"></a><br>
<b>J-pole: a higher tap, more ohms</b><br>
Along the section the resistance grows like sin² of the height, from almost 0 at the short to 3.4 kΩ at the top. So 50 Ω sits at 3.8 cm and 200 Ω at 7.2 cm, where a 4:1 balun feeds it.<br>
<b>Try</b> <code>set j_pole.feeder_z0 300</code> and then <code>set j_pole.tap_wl 0.044</code> moves the tap to 9 cm, where ribbon cable fits without a balun.<br>
<code>demo j-pole-200-ohm</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-70cm.txt"><img src="img/demos/antennas-j-pole-70cm.png" alt="The same rod makes a broader J-pole"></a><br>
<b>The same rod makes a broader J-pole</b><br>
A J-pole of 6 mm rod for 435 MHz, only 50 cm tall. Counted in wavelengths the rod is three times as thick as at 146 MHz, so its end has 2.1 kΩ instead of 3.4 and the band under SWR 2 is 5.1 % wide instead of 3.5 %.<br>
<b>Try</b> <code>set j_pole.wire_diameter 2mm</code> moves the best match to 444 MHz and the SWR at 435 MHz to 2.1: every thickness needs its own lengths.<br>
<code>demo j-pole-70cm</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-by-the-book.txt"><img src="img/demos/antennas-j-pole-by-the-book.png" alt="J-pole cut to exactly λ/2 and λ/4"></a><br>
<b>J-pole cut to exactly λ/2 and λ/4</b><br>
Both lengths straight from the textbook, and the match lands at 143.4 MHz instead of 146, with SWR 2 where it should be 1. A real wire acts longer than it is, so λ/2 is 5 % too long.<br>
<b>Try</b> <code>set j_pole.radiator_wl 0.4765</code> brings SWR 1.3, and then <code>set j_pole.section_wl 0.253</code>, a hair over λ/4, SWR 1.0.<br>
<code>demo j-pole-by-the-book</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/j-pole-ribbon.txt"><img src="img/demos/antennas-j-pole-ribbon.png" alt="A J-pole made of TV ribbon"></a><br>
<b>A J-pole made of TV ribbon</b><br>
The roll-up J-pole of 300 Ω ribbon cable for the 2 m band: the plastic slows the wave to 0.82 c, so the section is 42.5 cm and not 52, while the radiator stays 99 cm. The thin wire costs bandwidth: 3.4 MHz for SWR 2.<br>
<b>Try</b> <code>set j_pole.section_wl 0.2523</code> is the section of someone who forgot the plastic: the SWR jumps over 50.<br>
<code>demo j-pole-ribbon</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/mast-downtilt.txt"><img src="img/demos/antennas-mast-downtilt.png" alt="A mobile mast looks 8° down"></a><br>
<b>A mobile mast looks 8° down</b><br>
Eight dipoles in a tall pipe, 0.8 λ apart, each fed 40° ahead of the one below: the flat disc becomes a shallow cone, 8° below the horizon all round, with 11.1 dBi. Nothing on the mast is tilted.<br>
<b>Try</b> <code>set steer_deg 90</code> makes the disc flat again, and half of its power flies over the town.<br>
<code>demo mast-downtilt</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/scan-loss.txt"><img src="img/demos/antennas-scan-loss.png" alt="Asked for 30°, got 35.6°"></a><br>
<b>Asked for 30°, got 35.6°</b><br>
Eight dipoles end to end, steered to 30° from the wire. A dipole sends little that way and pulls the sum toward 90°, so the beam lands at 35.6°, although the array factor below has its peak at 30° (yellow).<br>
<b>Try</b> <code>set element isotropic</code> takes the pattern of the element away, and the beam stands at 30.0°.<br>
<code>demo scan-loss</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/sparse-row.txt"><img src="img/demos/antennas-sparse-row.png" alt="Five elements that pretend to be seventeen"></a><br>
<b>Five elements that pretend to be seventeen</b><br>
Five dipoles 2 λ apart are as long as seventeen at λ/2, and the beam is as narrow, 5.2° against 6.0°. But eight beams leave instead of two, and the gain is 9.0 dBi instead of 15.7: length buys sharpness, only number buys gain.<br>
<b>Try</b> <code>set elements 17</code> and then <code>set spacing_wl 0.5</code> leaves two beams, the wanted one and its mirror image.<br>
<code>demo sparse-row</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/steer-60.txt"><img src="img/demos/antennas-steer-60.png" alt="Steered 60°, a second beam wakes up"></a><br>
<b>Steered 60°, a second beam wakes up</b><br>
Sixteen dipoles 0.6 λ apart, with the beam 60° off broadside (30° from the row). The limit for that is λ/(1 + sin 60°) = 0.54 λ, so a grating lobe as strong as the beam leaves at 143°, off to the left.<br>
<b>Try</b> <code>set spacing_wl 0.5</code> and then <code>set steer_deg 30</code> removes the second beam, and the gain rises from 11.0 to 12.9 dBi.<br>
<code>demo steer-60</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/thirty-two.txt"><img src="img/demos/antennas-thirty-two.png" alt="32 elements: 18.5 dBi and 3.2°"></a><br>
<b>32 elements: 18.5 dBi and 3.2°</b><br>
Each time the number doubles, the beam halves and the gain rises 3 dB: 8, 16, 32 dipoles give 12.4, 15.5, 18.5 dBi. Only the first side lobe (yellow) stays where it was, at -13 dB.<br>
<b>Try</b> <code>set taper binomial</code> removes the side lobes, for a price: the beam grows from 3.2° to 10.9° and 5 dB of gain are gone.<br>
<code>demo thirty-two</code>
</td>
<td width="50%" valign="top">
<a href="../demos/antennas/tiny-dipole.txt"><img src="img/demos/antennas-tiny-dipole.png" alt="A tiny dipole has almost full gain"></a><br>
<b>A tiny dipole has almost full gain</b><br>
This dipole is λ/20 long, yet it has 1.76 dBi, only 0.4 dB less than a half-wave dipole. Its weak point is the resistance, 0.49 Ω at the feed instead of 73 Ω: one ohm of loss in wire and coil eats two thirds of the power.<br>
<b>Try</b> <code>set length_wl 0.5</code> makes the ring hardly flatter (2.15 dBi), but the resistance 150 times higher.<br>
<code>demo tiny-dipole</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/antennas/two-slits.txt"><img src="img/demos/antennas-two-slits.png" alt="Young&#x27;s two slits, made with antennas"></a><br>
<b>Young's two slits, made with antennas</b><br>
Two sources 2 λ apart, in phase: along the dashed lines the paths differ by 0, 1 or 2 λ and the waves add, between them they cancel. That makes 8 equal beams in this plane.<br>
<b>Try</b> <code>set phase_deg 180</code> swaps beams and nulls, and straight ahead there is silence.<br>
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
two dipoles λ/2 apart, one the negative of the other. On the plane midway between them their waves cancel, the dark line; along the row the half-wave path puts them in step. D = 2.80.<br>
<b>Try</b> <code>set field.spacing_wl 0.125</code>: this is the W8JK of the radio amateurs. The waves nearly cancel everywhere, and still D rises to 3.93.<br>
<code>demo antiphase-pair</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/binomial.txt"><img src="img/demos/field-binomial.png" alt="Five dipoles without side lobes"></a><br>
<b>Five dipoles without side lobes</b><br>
currents 1:4:6:4:1 at λ/2 spacing. The pattern factor is cos⁴, which has one beam to each side and nothing else: the walls fade evenly to dark. D = 7.85.<br>
<b>Try</b> <code>set field.taper uniform</code>: a side lobe 12 dB down appears beside the beam, which gets narrower, 21° instead of 30°, and D rises to 10.6.<br>
<code>demo binomial</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/e-spins.txt"><img src="img/demos/field-e-spins.png" alt="A straight wire makes E spin"></a><br>
<b>A straight wire makes E spin</b><br>
the path that the tip of E draws in one period, round a short vertical dipole. About 0.3 λ beside the axis it is a circle: there the radial and the sideways part of E are equal and 90° apart.<br>
<b>Try</b> <code>set field.element dipole</code>: a half-wave wire does the same, all along both sides of it.<br>
<code>demo e-spins</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/endfire.txt"><img src="img/demos/field-endfire.png" alt="Push the phase too far, on purpose"></a><br>
<b>Push the phase too far, on purpose</b><br>
ten dipoles λ/4 apart. A phase step of −90° points the beam along the row with D = 12; Hansen and Woodyard take −108° and get D = 22.7 from the same wires, for higher side lobes.<br>
<b>Try</b> <code>set field.phase_deg -90</code>: seen from above, the beam widens from 39° to 69° between its half-power points.<br>
<code>demo endfire</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/energy-twice.txt"><img src="img/demos/field-energy-twice.png" alt="Energy passes twice per period"></a><br>
<b>Energy passes twice per period</b><br>
the energy density round a dipole, seen from above. The bright rings are λ/2 apart, not λ, because energy goes as E²: a crest with E up and a trough with E down carry the same.<br>
<b>Try</b> <code>set field.slice.quantity ez</code>: now the rings of one colour are a full λ apart.<br>
<code>demo energy-twice</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/faster-than-light.txt"><img src="img/demos/field-faster-than-light.png" alt="Crests that outrun light"></a><br>
<b>Crests that outrun light</b><br>
a dipole 3 λ below the plane. Its crests leave at c, but where they cut the plane the rings move at c·r/ρ: 1.41 c at 3 λ from the middle, 1.12 c at 6 λ. Nothing travels that fast, only the pattern.<br>
<b>Try</b> <code>set field.slice.offset_wl 0</code>: in the plane of the dipole the rings are λ apart everywhere and move at c.<br>
<code>demo faster-than-light</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/halfwave-near.txt"><img src="img/demos/field-halfwave-near.png" alt="Beside a half-wave dipole, H rules"></a><br>
<b>Beside a half-wave dipole, H rules</b><br>
the probe sits 0.07 λ from the middle of the wire. |E|/|H| is only 102 Ω, and still E and H are exactly in phase: in this plane no power sloshes to and fro, however close you go.<br>
<b>Try</b> <code>set field.element hertzian</code>: a very short dipole at the same place has 720 Ω and 85° between E and H, almost a capacitor.<br>
<code>demo halfwave-near</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/huygens.txt"><img src="img/demos/field-huygens.png" alt="Huygens: points make a flat front"></a><br>
<b>Huygens: points make a flat front</b><br>
32 point sources in phase, λ/4 apart. Each sends circles; together they send straight crests as wide as the row, and circles only from its two ends.<br>
<b>Try</b> <code>set field.elements 1</code>: a single point, and nothing but circles.<br>
<code>demo huygens</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/long-wire.txt"><img src="img/demos/field-long-wire.png" alt="A 3 λ wire paints three belts"></a><br>
<b>A 3 λ wire paints three belts</b><br>
the power of a dipole 3 λ long on a globe of radius 11 λ. The strongest belts lean toward the wire, 46° from it; the one at the equator is 3 dB weaker. A long wire is not a strong broadside antenna.<br>
<b>Try</b> <code>set field.length_wl 2.5</code>: five belts, and the strongest only 32° from the wire.<br>
<code>demo long-wire</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/near-field-ends.txt"><img src="img/demos/field-near-field-ends.png" alt="Where the near field ends"></a><br>
<b>Where the near field ends</b><br>
a very short dipole and a probe at r = λ/2π. There |E|/|H| is 266 Ω and the two are 45° out of phase: halfway between a capacitor, 90°, and a wave, 377 Ω and 0°.<br>
<b>Try</b> <code>set field.probe.offset_wl [1, 0, 0]</code>: one wavelength out it is 367 Ω and 0.2°, a wave in all but name.<br>
<code>demo near-field-ends</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/off-the-end.txt"><img src="img/demos/field-off-the-end.png" alt="Off the end of the wire"></a><br>
<b>Off the end of the wire</b><br>
a probe 1.2 λ above a short dipole, right on its axis. E is there, but it points along the ray, falls as 1/r² and has no H beside it. So no power leaves this way: the yellow arrows of mean power fade out.<br>
<b>Try</b> <code>set field.probe.offset_wl [1.2, 0, 0]</code>: as far away, but beside the wire, E is 3.7 times as strong and comes with its H, 370 Ω.<br>
<code>demo off-the-end</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/too-close.txt"><img src="img/demos/field-too-close.png" alt="Too close to measure this antenna"></a><br>
<b>Too close to measure this antenna</b><br>
twelve dipoles and a probe 7 λ in front of them. The crests look perfect, but E is 6.4 dB below what the pattern promises: the far field starts at 2D²/λ = 61 λ.<br>
<b>Try</b> <code>set field.elements 4</code>: the shorter row has its far field from 5 λ on, and the same probe reads 0.1 dB low.<br>
<code>demo too-close</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/tower-downtilt.txt"><img src="img/demos/field-tower-downtilt.png" alt="How a cell tower looks down"></a><br>
<b>How a cell tower looks down</b><br>
eight dipoles on a mast, 0.8 λ apart, with a phase step of 40°. The beam points 8° below the horizon on every side at once, 8° wide, and D stays at 12.8.<br>
<b>Try</b> <code>set field.phase_deg 0</code> and <code>set field.tilt_deg 8</code>: a mast that leans looks down on the right, and up on the left.<br>
<code>demo tower-downtilt</code>
</td>
<td width="50%" valign="top">
<a href="../demos/field/two-beams.txt"><img src="img/demos/field-two-beams.png" alt="One phase step, two beams"></a><br>
<b>One phase step, two beams</b><br>
four dipoles λ apart, each the negative of its neighbour. Going 30° left or right makes the path λ/2 longer per step, so both sides are in step: two equal beams, and straight ahead a null.<br>
<b>Try</b> <code>set field.spacing_wl 0.5</code>: with λ/2 between them the beams move to the ends of the row.<br>
<code>demo two-beams</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/field/two-lambda-dipole.txt"><img src="img/demos/field-two-lambda-dipole.png" alt="The dipole that is deaf broadside"></a><br>
<b>The dipole that is deaf broadside</b><br>
a dipole 2 λ long. Its halves carry as much current up as down, so straight out from the middle everything cancels: four beams go out 57° from the wire, with D = 2.53. Arrows show the mean power.<br>
<b>Try</b> <code>set field.length_wl 1</code>: at half the length all of the current flows one way, and the beam is broadside with D = 2.41.<br>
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
a flat wave meets a strip 32 mm or 3.8 λ wide. Behind it are two dark lines and between them, on the axis, sound again: both edges are equally far from there, so their waves arrive in step.<br>
<b>Try</b> <code>set ultrasound.time.show peak</code>: the loudest pressure so far, with the bright line down the middle of the shadow.<br>
<code>demo arago-spot</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-cone.txt"><img src="img/demos/ultrasound-bat16-cone.png" alt="bat16 cannot tell up from down"></a><br>
<b>bat16 cannot tell up from down</b><br>
a row of 16 microphones, steered to 30°. The beam is no pencil but a piece of a cone round the row: it cuts a plane 10 cm up in a curved band. Along that band everything sounds the same to bat16.<br>
<b>Try</b> <code>set ultrasound.drive.off_axis_deg 0</code>: the cone opens into a flat fan, and the band becomes straight.<br>
<code>demo bat16-cone</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-endfire.txt"><img src="img/demos/ultrasound-bat16-endfire.png" alt="bat16 cannot look along itself"></a><br>
<b>bat16 cannot look along itself</b><br>
steered to 75°. The beam is 8.7° wide straight ahead and 12° at 45°, but here it is smeared out to the end of the row, and at −90° a second one is only 1.4 dB weaker.<br>
<b>Try</b> <code>set ultrasound.drive.off_axis_deg 60</code>: just usable, 18° wide and with the back quiet again.<br>
<code>demo bat16-endfire</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-horseshoe.txt"><img src="img/demos/ultrasound-bat16-horseshoe.png" alt="bat16 hears a horseshoe bat twice"></a><br>
<b>bat16 hears a horseshoe bat twice</b><br>
a greater horseshoe bat calls near 82 kHz. At that pitch the microphones are 1.02 λ apart, and a beam at 30° has a twin at −28° that is just as strong: left or right, bat16 cannot say.<br>
<b>Try</b> <code>set ultrasound.array.frequency 45kHz</code>: a common pipistrelle. The spacing is 0.56 λ, and there is one beam up to 51°.<br>
<code>demo bat16-horseshoe</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/bat16-uneven-gaps.txt"><img src="img/demos/ultrasound-bat16-uneven-gaps.png" alt="Half of bat16, without the ghost"></a><br>
<b>Half of bat16, without the ghost</b><br>
eight microphones are off, but unevenly. The gaps no longer repeat, so no second beam adds up: the worst lobe is 8.5 dB down, and the beam is 9.6° wide, as sharp as with all 16.<br>
<b>Try</b> <code>set ultrasound.array.dead_elements [1, 3, 5, 7, 9, 11, 13, 15]</code>: every second one off is also eight, and a full second beam appears at −30°.<br>
<code>demo bat16-uneven-gaps</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/blind-zone.txt"><img src="img/demos/ultrasound-blind-zone.png" alt="Why a sensor is blind up close"></a><br>
<b>Why a sensor is blind up close</b><br>
a transducer with Q = 20 goes on ringing after its burst, as long as sound needs for 21 cm and back. The echo of the rod at 10 cm lies on top of that ringing.<br>
<b>Try</b> <code>set ultrasound.time.q 5</code>: now it is quiet after 6.5 cm, and the echo stands alone.<br>
<code>demo blind-zone</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/chirp.txt"><img src="img/demos/ultrasound-chirp.png" alt="A chirp tells two rods apart"></a><br>
<b>A chirp tells two rods apart</b><br>
two rods, one 45 mm behind the other, and a chirp 103 mm long. In the signal, blue, their echoes run into each other; the matched filter, orange, squeezes each chirp to a peak: 206 mm and 252 mm.<br>
<b>Try</b> <code>set ultrasound.time.chirp_span 0</code>: the same length on one frequency gives one wide lump. This is why bats and radars chirp.<br>
<code>demo chirp</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/co2-lens.txt"><img src="img/demos/ultrasound-co2-lens.png" alt="A balloon of CO₂ focuses sound"></a><br>
<b>A balloon of CO₂ focuses sound</b><br>
a flat 40 kHz wave through a balloon 50 mm wide. Sound is slower in CO₂, 267 m/s against 344 in air, so the balloon bends it together like a glass ball bends light: a bright streak behind it.<br>
<b>Try</b> <code>set ultrasound.time.paint '[[0, 0.045, 0.025, "helium"]]'</code>: sound is faster in helium, and the same balloon now spreads it and leaves a shadow.<br>
<code>demo co2-lens</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/corner.txt"><img src="img/demos/ultrasound-corner.png" alt="A corner always sends sound back"></a><br>
<b>A corner always sends sound back</b><br>
a right-angled corner, turned by 32°. After two bounces the sound leaves the way it came, and a clear echo returns: 0.4 of the pressure that was sent.<br>
<b>Try</b> <code>set ultrasound.time.obstacle wall</code> and <code>set ultrasound.time.obstacle_turn_deg 32</code>: a wall turned as much throws the sound away, and the echo is 20 times smaller.<br>
<code>demo corner</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/dish.txt"><img src="img/demos/ultrasound-dish.png" alt="A dish makes circles flat"></a><br>
<b>A dish makes circles flat</b><br>
one element sends a short burst from the focus of a parabolic dish, 90 mm in front of it. It went out as a circle and comes back as a flat front as wide as the dish.<br>
<b>Try</b> <code>set ultrasound.array.dead_elements []</code>: all 23 elements send a flat wave, and the dish gathers it at the middle of the board.<br>
<code>demo dish</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/double-slit.txt"><img src="img/demos/ultrasound-double-slit.png" alt="Young&#x27;s two slits, with sound"></a><br>
<b>Young's two slits, with sound</b><br>
two gaps 3 λ apart in a hard wall. Behind it the waves cancel where one path is λ/2 longer: the dark lines at 9.6° and 30° on both sides.<br>
<b>Try</b> <code>set ultrasound.array.frequency 80kHz</code>: the gaps are now 6 λ apart, and the first dark lines move in to 4.8°.<br>
<code>demo double-slit</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/focus-too-far.txt"><img src="img/demos/ultrasound-focus-too-far.png" alt="You cannot focus beyond the near field"></a><br>
<b>You cannot focus beyond the near field</b><br>
a board of 6 × 6 told to focus at 35 cm. Its near field ends at 14 cm, and the level, bottom right, peaks at 11 cm and is 7 dB lower at the target. Beyond the near field a focus is just a beam.<br>
<b>Try</b> <code>set ultrasound.drive.target [0, 0, 0.08]</code>: inside the near field it works, a spot 15 mm wide and 12 dB louder.<br>
<code>demo focus-too-far</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/hifu-grain.txt"><img src="img/demos/ultrasound-hifu-grain.png" alt="A hot grain and its six ghosts"></a><br>
<b>A hot grain and its six ghosts</b><br>
331 elements at 1 MHz press 5.6 MPa into a grain 3 mm wide and 22 mm long, 8 cm deep in tissue. They stand 2.6 λ apart, so six grating lobes appear round it, only 8 dB weaker.<br>
<b>Try</b> <code>set ultrasound.array.layout spiral</code> and <code>set ultrasound.array.elements 256</code>: nothing repeats any more, and the ghosts melt into a faint ring.<br>
<code>demo hifu-grain</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/levitator.txt"><img src="img/demos/ultrasound-levitator.png" alt="The standing wave that holds beads"></a><br>
<b>The standing wave that holds beads</b><br>
a 40 kHz board and a hard wall 43 mm in front of it, ten half waves. Out and back add to a standing wave: in the dark lines, 4.3 mm apart, there is almost no pressure. A levitator parks its beads there.<br>
<b>Try</b> <code>set ultrasound.array.frequency 25kHz</code>: the lines move apart to 6.9 mm, half of the new wavelength.<br>
<code>demo levitator</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/moth.txt"><img src="img/demos/ultrasound-moth.png" alt="The moth beside the tree"></a><br>
<b>The moth beside the tree</b><br>
one shot, heard by bat16. The strong echo has side lobes all round, a string of false spots. One of them is a real moth, 22 dB weaker than the tree and 30° beside it.<br>
<b>Try</b> <code>set ultrasound.imaging.receive_window hann</code>: the string vanishes and the moth stays, for a tree that is 25 cm wide instead of 15.<br>
<code>demo moth</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/near-field-peaks.txt"><img src="img/demos/ultrasound-near-field-peaks.png" alt="A silent spot before a loud disc"></a><br>
<b>A silent spot before a loud disc</b><br>
a disc of 91 parts, 12 mm wide, all in phase in water at 1 MHz. On the axis the middle and the rim cancel 11 mm in front of it, 25 dB down; the last and loudest place is at a²/λ = 24 mm.<br>
<b>Try</b> <code>set ultrasound.array.frequency 2MHz</code>: both move out to twice the distance, 24 mm and 49 mm.<br>
<code>demo near-field-peaks</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/one-bit-phases.txt"><img src="img/demos/ultrasound-one-bit-phases.png" alt="One-bit phases make a twin beam"></a><br>
<b>One-bit phases make a twin beam</b><br>
16 elements steered to 25° with only two phases, 0° and 180°, as when a driver just swaps its wires. Plus and minus know no left or right, so an equal beam goes to the other side, and 3.9 dB are lost.<br>
<b>Try</b> <code>set ultrasound.drive.phase_steps 4</code>: with quarter turns the twin is gone, the loss is 0.8 dB and the worst lobe 8.6 dB down.<br>
<code>demo one-bit-phases</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/phases-only.txt"><img src="img/demos/ultrasound-phases-only.png" alt="Phases alone cannot steer short bursts"></a><br>
<b>Phases alone cannot steer short bursts</b><br>
bat16 as a sender aimed at 30° with 3-cycle bursts. All elements fire at once with the right phases, so the bursts arrive one after the other: no beam, only a smear along the dashed line.<br>
<b>Try</b> <code>set ultrasound.time.true_delays on</code>: now the elements also start one after the other, and the burst flies along the line in one piece.<br>
<code>demo phases-only</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/piston-lobes.txt"><img src="img/demos/ultrasound-piston-lobes.png" alt="Big against the wave, narrow in beam"></a><br>
<b>Big against the wave, narrow in beam</b><br>
one 10 mm transducer at 150 kHz, 4.4 λ wide. The first silent direction is at sin θ = 1.22 λ/D, 16°, and the ring beside it is 17.6 dB down: the same rings as round a star in a telescope.<br>
<b>Try</b> <code>set ultrasound.array.frequency 40kHz</code>: only 1.2 λ wide, it has no silent direction and is 75° wide.<br>
<code>demo piston-lobes</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/range-pair.txt"><img src="img/demos/ultrasound-range-pair.png" alt="Short bursts tell near from far"></a><br>
<b>Short bursts tell near from far</b><br>
two points in tissue, 1.5 mm apart in depth, and a 3 MHz burst of 8 cycles. One echo is still sounding when the next one starts: a single lump, 2.1 mm for each point.<br>
<b>Try</b> <code>set ultrasound.imaging.burst_cycles 2</code>: each echo is 0.75 mm long, and there is a dip of 20 dB between the two.<br>
<code>demo range-pair</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/tilted-plate.txt"><img src="img/demos/ultrasound-tilted-plate.png" alt="A smooth wall hides at an angle"></a><br>
<b>A smooth wall hides at an angle</b><br>
bat16 scans a smooth plate, 25 cm long and tilted by 25°. Like a mirror it throws the sound away, and only its two ends send an echo back: it looks like two things with nothing between.<br>
<b>Try</b> <code>set ultrasound.imaging.plate_tilt_deg 0</code>: facing the array, it answers from its middle.<br>
<code>demo tilted-plate</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/total-focus.txt"><img src="img/demos/ultrasound-total-focus.png" alt="One focus is not enough"></a><br>
<b>One focus is not enough</b><br>
a 3 MHz sector scan whose sending beam is focused at 15 mm. The points near that depth are sharp; the deeper ones grow whiskers, and the last is 2.2 mm wide.<br>
<b>Try</b> <code>set ultrasound.imaging.method total-focus</code>: each element sends once and the computer focuses on every point. The whiskers vanish, the last point is 1.6 mm wide.<br>
<code>demo total-focus</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/two-points-merge.txt"><img src="img/demos/ultrasound-two-points-merge.png" alt="Two points, just not resolved"></a><br>
<b>Two points, just not resolved</b><br>
bat16 looks at two points 52 mm apart, half a metre away. That is 0.8 λR/D, less than the beam is wide, and they melt into one spot.<br>
<b>Try</b> <code>set ultrasound.imaging.pair_gap 1.2</code>: at 78 mm a valley opens between them, and one can count to two.<br>
<code>demo two-points-merge</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/vortex-hole.txt"><img src="img/demos/ultrasound-vortex-hole.png" alt="More turns, a wider hole"></a><br>
<b>More turns, a wider hole</b><br>
the phases run three times round the board. On the axis every phase meets its opposite: exact silence, in a ring of sound 24 mm across.<br>
<b>Try</b> <code>set ultrasound.drive.turns 1</code>: the ring shrinks to 11 mm and gets 5.5 dB louder.<br>
<code>demo vortex-hole</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/ultrasound/whisper.txt"><img src="img/demos/ultrasound-whisper.png" alt="The whispering gallery"></a><br>
<b>The whispering gallery</b><br>
the lowest element whispers, the highest one listens; they sit in the two foci of an elliptic wall. Every path between them is 150 mm long, so all of the sound arrives at once: the peak at 75 mm, half the way.<br>
<b>Try</b> <code>set ultrasound.time.receiver 8</code>: the element in the middle hears only about a tenth of it.<br>
<code>demo whisper</code>
</td>
<td width="50%" valign="top">
<a href="../demos/ultrasound/wrong-beam-wins.txt"><img src="img/demos/ultrasound-wrong-beam-wins.png" alt="When the wrong beam wins"></a><br>
<b>When the wrong beam wins</b><br>
10 mm parts are 1.16 λ apart. Steered to 35°, the board sends a grating lobe to −16°, and it is 3.2 dB stronger than the beam, because each part itself is louder near its own axis.<br>
<b>Try</b> <code>set ultrasound.array.frequency 20kHz</code>: now the pitch is 0.58 λ, and only the wanted beam is left.<br>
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
bat16 an octave low, at 20 kHz, so that it solves fast; places and heights of its three cans are guesses. For echoes almost in the plane of the board board and cans make false copies of typically −11.0 dB, −4.4 dB at worst, where the 16 microphones alone show −30 dB.<br>
<b>Try</b> <code>set acoustics.array.echoes in-front</code>: from in front of the board the typical copy is only −22.6 dB, the worst −15.0 dB.<br>
<code>demo bat16-along-the-board</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/board-doubles.txt"><img src="img/demos/acoustics-board-doubles.png" alt="A board doubles the sound, almost"></a><br>
<b>A board doubles the sound, almost</b><br>
one microphone in the middle of a bare 60 × 50 mm board, 30 kHz. An endless plate would give +6.0 dB over open air everywhere in front (dashed line); the edges send sound back and make it ripple between about +5.1 and +7.3 dB up to 60° along the board. Below the board it stays under 0 dB.<br>
<b>Try</b> <code>set acoustics.frequency 10kHz</code>, then <code>solve</code>: the board is now less than 2 λ wide, and straight up the +6.3 dB shrink to +1.6 dB.<br>
<code>demo board-doubles</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/board-too-small.txt"><img src="img/demos/acoustics-board-too-small.png" alt="A board that the sound overlooks"></a><br>
<b>A board that the sound overlooks</b><br>
the same 60 × 50 mm board at 1 kHz, where λ is 34 cm. The microphone hears all round like one in open air, +0.6 dB at most: a plate doubles the pressure only if it is not small against the wavelength.<br>
<b>Try</b> <code>set acoustics.frequency 5kHz</code>, then <code>solve</code>: straight up it hears +10.4 dB, more than an endless plate gives, because the sound from all edges arrives there almost in step.<br>
<code>demo board-too-small</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/bright-spot-behind.txt"><img src="img/demos/acoustics-bright-spot-behind.png" alt="A bright spot behind the board"></a><br>
<b>A bright spot behind the board</b><br>
a microphone in the middle of a round board, 40 mm wide, sends at 40 kHz. Straight below, where the shadow should be deepest, runs a bright beam, far away +1.8 dB over open air as if no board were there: the whole edge is equally far from there and acts as a second source, in step all round.<br>
<b>Try</b> <code>set acoustics.m1.x 8mm</code>, then <code>solve</code>: off the middle the edge is no longer equally far, and the beam behind the board leans away and splits.<br>
<code>demo bright-spot-behind</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/can-distance.txt"><img src="img/demos/acoustics-can-distance.png" alt="Moving the can hardly helps"></a><br>
<b>Moving the can hardly helps</b><br>
echoes almost along the board, eight microphones at y = 13 mm, and a can that moves from 10 to 25 mm behind them. The typical false copy stays between −9.7 and −12.7 dB: at two and a half times the distance the can still sends the echo on at nearly the same strength.<br>
<b>Try</b> <code>part remove c1</code>, <code>solve</code>, then <code>set acoustics.view array</code>: without the can the typical copy of the plain way is −28.5 dB.<br>
<code>demo can-distance</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/can-shadow.txt"><img src="img/demos/acoustics-can-shadow.png" alt="The shadow of a can"></a><br>
<b>The shadow of a can</b><br>
sound goes the same way back, so the microphone sends here: 30 kHz, λ = 11.4 mm, beside a can 12.5 mm wide. The near side of the can is bright; behind it the board lies in a shadow, with a streak more than 30 dB down.<br>
<b>Try</b> <code>set acoustics.slice.plane x-y</code>, then <code>set acoustics.slice.at 10mm</code>: the slice lies flat, 10 mm over the board, and shows the shadow from above.<br>
<code>demo can-shadow</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/coarse-is-enough.txt"><img src="img/demos/acoustics-coarse-is-enough.png" alt="Coarse and fine agree far away"></a><br>
<b>Coarse and fine agree far away</b><br>
a microphone 12 mm beside a can on a 40 mm board at 20 kHz, solved twice. With 992 unknowns it hears +8.6 dB straight up and a deepest dip of −5.4 dB; with 1,915, on the screen, the same to a tenth of a dB.<br>
<b>Try</b> <code>set acoustics.detail coarse</code>, then <code>solve</code>: the curves do not visibly move.<br>
<code>demo coarse-is-enough</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/eight-send-one-beam.txt"><img src="img/demos/acoustics-eight-send-one-beam.png" alt="Eight small senders, one slanted beam"></a><br>
<b>Eight small senders, one slanted beam</b><br>
eight openings of 1 mm, half a wavelength apart at 40 kHz, each a little later than its neighbour. One alone would send round waves; together they send a straight front towards 30°. For microphones it is the same picture backwards.<br>
<b>Try</b> <code>set acoustics.array.echo_deg -45</code>: the beam swings to the other side at once, without a new solve.<br>
<code>demo eight-send-one-beam</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/half-wave-limit.txt"><img src="img/demos/acoustics-half-wave-limit.png" alt="Too high for the spacing"></a><br>
<b>Too high for the spacing</b><br>
eight microphones 4.29 mm apart, half a wavelength at 40 kHz, on a small bare board. Above that the array takes one direction for another: at 45 kHz the worst false copy is as loud as the echo, at 60 kHz the typical one too.<br>
<b>Try</b> <code>set acoustics.study.figure width</code>: the right plot shows why one goes there all the same, the beam narrows from 22° at 30 kHz to 10.9° at 60 kHz.<br>
<code>demo half-wave-limit</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/low-parts.txt"><img src="img/demos/acoustics-low-parts.png" alt="How tall may a part be?"></a><br>
<b>How tall may a part be?</b><br>
a block 20 × 4 mm lies 9 mm behind eight microphones and grows from 0.5 to 6.5 mm; echoes come almost along the board at 40 kHz, λ = 8.6 mm. At 0.5 mm the typical false copy is −28 dB, at 1.5 mm −22 dB, at 6.5 mm −10 dB: only flat parts are harmless.<br>
<b>Try</b> <code>set acoustics.study.figure pointing</code>: from 4.5 mm on some echoes appear about 20° beside their true direction.<br>
<code>demo low-parts</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/mesh.txt"><img src="img/demos/acoustics-mesh.png" alt="What the solver sees"></a><br>
<b>What the solver sees</b><br>
only surfaces are cut into triangles, none of the air: 1,345 corners, one unknown each. At 20 kHz the edges may be 1/4 of a wavelength, 4.3 mm; they are finer along the rim of the board and round the microphone, where the pressure changes fast.<br>
<b>Try</b> <code>set acoustics.detail fine</code>, then <code>solve</code>: triangles of 1/8 of a wavelength, 2,950 unknowns, and the picture stays nearly the same.<br>
<code>demo mesh</code>
</td>
<td width="50%" valign="top">
<a href="../demos/acoustics/slot-resonance.txt"><img src="img/demos/acoustics-slot-resonance.png" alt="Two walls make a microphone louder"></a><br>
<b>Two walls make a microphone louder</b><br>
walls 4 mm high stand on both sides of a microphone, 6 mm apart, at 20 kHz. Straight up it hears +11.3 dB, 5.3 dB more than an endless plate would give; in return there is a deep notch near ±50° to the sides.<br>
<b>Try</b> <code>part remove b1</code>, <code>part remove b2</code>, then <code>solve</code>: without walls straight up is +5.7 dB, and the notches are gone.<br>
<code>demo slot-resonance</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="../demos/acoustics/three-ways-to-steer.txt"><img src="img/demos/acoustics-three-ways-to-steer.png" alt="One can, three ways to listen"></a><br>
<b>One can, three ways to listen</b><br>
eight microphones, a can 14 mm behind them, an echo from 20° almost in the plane of the board. Steered by places alone, the array shows false copies, the strongest at −11.2 dB; calibrated with the solved patterns −18.5 dB; the sharp method −27.3 dB.<br>
<b>Try</b> <code>set acoustics.array.echoes in-front</code>: for echoes from in front the typical copy of the plain way falls from −10.4 to −14.9 dB.<br>
<code>demo three-ways-to-steer</code>
</td>
</tr>
</table>
