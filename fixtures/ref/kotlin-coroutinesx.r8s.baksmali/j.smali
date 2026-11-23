.class public final Lj;
.super Lf6;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# static fields
.field public static final synthetic i:J


# instance fields
.field private volatile synthetic _disposer$volatile:Ljava/lang/Object;

.field public final f:Lz;

.field public g:Lo3;

.field public final synthetic h:Ll;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Lj;

    .line 4
    .line 5
    const-string v2, "_disposer$volatile"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v1

    .line 11
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v0

    .line 15
    sput-wide v0, Lj;->i:J

    .line 16
    .line 17
    return-void
.end method

.method public constructor <init>(Ll;Lz;)V
    .registers 3

    .line 1
    iput-object p1, p0, Lj;->h:Ll;

    .line 2
    .line 3
    invoke-direct {p0}, Lo6;-><init>()V

    .line 4
    .line 5
    .line 6
    iput-object p2, p0, Lj;->f:Lz;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final n(Ljava/lang/Throwable;)V
    .registers 7

    .line 1
    const/4 v0, 0x0

    .line 2
    iget-object v1, p0, Lj;->f:Lz;

    .line 3
    .line 4
    if-eqz p1, :cond_0

    .line 5
    .line 6
    new-instance v2, La1;

    .line 7
    .line 8
    invoke-direct {v2, p1, v0}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 9
    .line 10
    .line 11
    const/4 p1, 0x0

    .line 12
    invoke-virtual {v1, v2, p1}, Lz;->C(Ljava/lang/Object;Lq7;)Lp2;

    .line 13
    .line 14
    .line 15
    move-result-object p1

    .line 16
    if-eqz p1, :cond_4

    .line 17
    .line 18
    sget-boolean p1, La3;->a:Z

    .line 19
    .line 20
    iget p1, v1, Lm3;->c:I

    .line 21
    .line 22
    invoke-virtual {v1, p1}, Lz;->q(I)V

    .line 23
    .line 24
    .line 25
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 26
    .line 27
    sget-wide v0, Lj;->i:J

    .line 28
    .line 29
    invoke-virtual {p1, p0, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p0

    .line 33
    check-cast p0, Lk;

    .line 34
    .line 35
    if-eqz p0, :cond_4

    .line 36
    .line 37
    invoke-virtual {p0}, Lk;->b()V

    .line 38
    .line 39
    .line 40
    return-void

    .line 41
    :cond_0
    sget-object p1, Ll;->b:Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;

    .line 42
    .line 43
    iget-object p0, p0, Lj;->h:Ll;

    .line 44
    .line 45
    invoke-virtual {p1, p0}, Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;->decrementAndGet(Ljava/lang/Object;)I

    .line 46
    .line 47
    .line 48
    move-result p1

    .line 49
    if-nez p1, :cond_4

    .line 50
    .line 51
    iget-object p0, p0, Ll;->a:[Lg3;

    .line 52
    .line 53
    new-instance p1, Ljava/util/ArrayList;

    .line 54
    .line 55
    array-length v2, p0

    .line 56
    invoke-direct {p1, v2}, Ljava/util/ArrayList;-><init>(I)V

    .line 57
    .line 58
    .line 59
    array-length v2, p0

    .line 60
    :goto_0
    if-ge v0, v2, :cond_3

    .line 61
    .line 62
    aget-object v3, p0, v0

    .line 63
    .line 64
    invoke-virtual {v3}, Lj6;->C()Ljava/lang/Object;

    .line 65
    .line 66
    .line 67
    move-result-object v3

    .line 68
    instance-of v4, v3, Ls5;

    .line 69
    .line 70
    if-nez v4, :cond_2

    .line 71
    .line 72
    instance-of v4, v3, La1;

    .line 73
    .line 74
    if-nez v4, :cond_1

    .line 75
    .line 76
    invoke-static {v3}, Ly8;->n(Ljava/lang/Object;)Ljava/lang/Object;

    .line 77
    .line 78
    .line 79
    move-result-object v3

    .line 80
    invoke-virtual {p1, v3}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 81
    .line 82
    .line 83
    add-int/lit8 v0, v0, 0x1

    .line 84
    .line 85
    goto :goto_0

    .line 86
    :cond_1
    check-cast v3, La1;

    .line 87
    .line 88
    iget-object p0, v3, La1;->a:Ljava/lang/Throwable;

    .line 89
    .line 90
    throw p0

    .line 91
    :cond_2
    const-string p0, "This job has not completed yet"

    .line 92
    .line 93
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 94
    .line 95
    .line 96
    return-void

    .line 97
    :cond_3
    invoke-virtual {v1, p1}, Lz;->j(Ljava/lang/Object;)V

    .line 98
    .line 99
    .line 100
    :cond_4
    return-void
.end method
