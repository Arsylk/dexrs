.class public final Lf;
.super Ljava/lang/Object;
.source "r8-map-id-bece0357e7bcb30281d152cb18bba5c2dc9a499987735ca0838444cb7867db98"


# static fields
.field public static final synthetic k:[Lg0;


# instance fields
.field public final a:Lv0;

.field public final b:Lx0;

.field public final c:Ld;

.field public final d:Le;

.field public final e:Lm0;

.field public final f:Li0;

.field public final g:Ls0;

.field public final h:Ljava/util/LinkedHashMap;

.field public final i:Ljava/util/LinkedHashMap;

.field public j:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 9

    .line 1
    new-instance v0, Lk0;

    .line 2
    .line 3
    const-string v1, "observed"

    .line 4
    .line 5
    const-string v2, "getObserved()I"

    .line 6
    .line 7
    invoke-direct {v0, v1, v2}, Lk0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    new-instance v1, Lk0;

    .line 11
    .line 12
    const-string v2, "vetoed"

    .line 13
    .line 14
    const-string v3, "getVetoed()I"

    .line 15
    .line 16
    invoke-direct {v1, v2, v3}, Lk0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 17
    .line 18
    .line 19
    new-instance v2, Lk0;

    .line 20
    .line 21
    const-string v3, "late"

    .line 22
    .line 23
    const-string v4, "getLate()Ljava/lang/String;"

    .line 24
    .line 25
    invoke-direct {v2, v3, v4}, Lk0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 26
    .line 27
    .line 28
    new-instance v3, Lk0;

    .line 29
    .line 30
    const-string v4, "level"

    .line 31
    .line 32
    const-string v5, "getLevel()D"

    .line 33
    .line 34
    invoke-direct {v3, v4, v5}, Lk0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 35
    .line 36
    .line 37
    new-instance v4, Lq0;

    .line 38
    .line 39
    const-string v5, "fixed"

    .line 40
    .line 41
    const-string v6, "getFixed()I"

    .line 42
    .line 43
    invoke-direct {v4, v5, v6}, Lq0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 44
    .line 45
    .line 46
    new-instance v5, Lq0;

    .line 47
    .line 48
    const-string v6, "name"

    .line 49
    .line 50
    const-string v7, "getName()Ljava/lang/String;"

    .line 51
    .line 52
    invoke-direct {v5, v6, v7}, Lq0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 53
    .line 54
    .line 55
    new-instance v6, Lq0;

    .line 56
    .line 57
    const-string v7, "port"

    .line 58
    .line 59
    const-string v8, "getPort()I"

    .line 60
    .line 61
    invoke-direct {v6, v7, v8}, Lq0;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 62
    .line 63
    .line 64
    const/4 v7, 0x7

    .line 65
    new-array v7, v7, [Lg0;

    .line 66
    .line 67
    const/4 v8, 0x0

    .line 68
    aput-object v0, v7, v8

    .line 69
    .line 70
    const/4 v0, 0x1

    .line 71
    aput-object v1, v7, v0

    .line 72
    .line 73
    const/4 v0, 0x2

    .line 74
    aput-object v2, v7, v0

    .line 75
    .line 76
    const/4 v0, 0x3

    .line 77
    aput-object v3, v7, v0

    .line 78
    .line 79
    const/4 v0, 0x4

    .line 80
    aput-object v4, v7, v0

    .line 81
    .line 82
    const/4 v0, 0x5

    .line 83
    aput-object v5, v7, v0

    .line 84
    .line 85
    const/4 v0, 0x6

    .line 86
    aput-object v6, v7, v0

    .line 87
    .line 88
    sput-object v7, Lf;->k:[Lg0;

    .line 89
    .line 90
    return-void
.end method

.method public constructor <init>(Ljava/util/LinkedHashMap;)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    new-instance v0, Lc;

    .line 5
    .line 6
    const/4 v1, 0x0

    .line 7
    invoke-direct {v0, v1}, Lc;-><init>(B)V

    .line 8
    .line 9
    .line 10
    new-instance v1, Lv0;

    .line 11
    .line 12
    invoke-direct {v1, v0}, Lv0;-><init>(Lh;)V

    .line 13
    .line 14
    .line 15
    iput-object v1, p0, Lf;->a:Lv0;

    .line 16
    .line 17
    new-instance v0, Lc;

    .line 18
    .line 19
    const/4 v1, 0x1

    .line 20
    invoke-direct {v0, v1}, Lc;-><init>(B)V

    .line 21
    .line 22
    .line 23
    new-instance v1, Lx0;

    .line 24
    .line 25
    invoke-direct {v1}, Ljava/lang/Object;-><init>()V

    .line 26
    .line 27
    .line 28
    iput-object v0, v1, Lx0;->a:Lc;

    .line 29
    .line 30
    sget-object v0, Lw0;->a:Lw0;

    .line 31
    .line 32
    iput-object v0, v1, Lx0;->b:Ljava/lang/Object;

    .line 33
    .line 34
    iput-object v1, p0, Lf;->b:Lx0;

    .line 35
    .line 36
    new-instance v0, Ld;

    .line 37
    .line 38
    invoke-direct {v0, p0}, Ld;-><init>(Lf;)V

    .line 39
    .line 40
    .line 41
    iput-object v0, p0, Lf;->c:Ld;

    .line 42
    .line 43
    new-instance v0, Le;

    .line 44
    .line 45
    invoke-direct {v0}, Ln0;-><init>()V

    .line 46
    .line 47
    .line 48
    iput-object v0, p0, Lf;->d:Le;

    .line 49
    .line 50
    new-instance v0, Lm0;

    .line 51
    .line 52
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 53
    .line 54
    .line 55
    iput-object v0, p0, Lf;->e:Lm0;

    .line 56
    .line 57
    new-instance v0, Li0;

    .line 58
    .line 59
    invoke-direct {v0}, Li0;-><init>()V

    .line 60
    .line 61
    .line 62
    iput-object v0, p0, Lf;->f:Li0;

    .line 63
    .line 64
    const/4 v0, 0x7

    .line 65
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 66
    .line 67
    .line 68
    move-result-object v0

    .line 69
    invoke-static {v0}, Lfx/kotlin/delegation/DelegationKt;->constant(Ljava/lang/Object;)Ls0;

    .line 70
    .line 71
    .line 72
    move-result-object v0

    .line 73
    iput-object v0, p0, Lf;->g:Ls0;

    .line 74
    .line 75
    iput-object p1, p0, Lf;->h:Ljava/util/LinkedHashMap;

    .line 76
    .line 77
    iput-object p1, p0, Lf;->i:Ljava/util/LinkedHashMap;

    .line 78
    .line 79
    const-string p1, ""

    .line 80
    .line 81
    iput-object p1, p0, Lf;->j:Ljava/lang/String;

    .line 82
    .line 83
    return-void
.end method
