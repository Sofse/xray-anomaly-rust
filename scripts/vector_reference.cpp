// Compile against the reference checkout. Only declarations needed to parse
// unrelated template members are supplied here. No vector bodies are copied.
#include <cmath>
#include <limits>
#include <iostream>
#include <iomanip>
#include <cassert>
#define ICF inline
#define VERIFY assert
using BOOL = int;
using s32 = int;
constexpr bool TRUE=true, FALSE=false;
constexpr float EPS_L=1e-3f, EPS=1e-5f;
struct CRandom { float randF(float); float randFs(float); };
extern CRandom Random;
using std::abs;
using std::min;
using std::max;
#define _abs std::abs
#define IC inline
#include "reference_sqrt.inc"
#include "xrCore/_vector3d.h"

int main() {
    Fvector a,b;
    std::cout << std::setprecision(9);
    while (std::cin >> a.x >> a.y >> a.z >> b.x >> b.y >> b.z) {
        Fvector n=a, m=a, c, hp;
        hp.setHP(a.getH(), a.getP());
        n.normalize_safe();
        m.normalize_safe(b);
        c.crossproduct(a,b);
        std::cout << a.distance_to(b) << ' ' << a.distance_to_sqr(b) << ' '
                  << a.distance_to_xz(b) << ' ' << a.distance_to_xz_sqr(b) << ' '
                  << a.dotproduct(b) << ' ' << a.magnitude() << ' ' << a.getH() << ' ' << a.getP();
        for (auto v : {n,m,c,hp}) std::cout << ' ' << v.x << ' ' << v.y << ' ' << v.z;
        std::cout << '\n';
    }
}
