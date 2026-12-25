import { INITIAL_PACE, measure, remaining } from './pace';

describe('débit d’un transfert', () => {
  it('se mesure entre deux avancements assez espacés', () => {
    let pace = measure(INITIAL_PACE, 0, 1000);
    expect(remaining(pace, 100)).toBeNull();
    expect(measure(pace, 50, 1200)).toBe(pace);
    pace = measure(pace, 1000, 2000);
    expect(pace.speed).toBe(1000);
    expect(remaining(pace, 2500)).toBe(3);
  });

  it('est lissé, et ne promet rien quand plus rien n’avance', () => {
    const pace = measure({ at: 1000, bytes: 0, speed: 1000 }, 0, 2000);
    expect(pace.speed).toBeCloseTo(700);
    expect(remaining({ at: 1, bytes: 0, speed: 0 }, 10)).toBeNull();
  });
});
