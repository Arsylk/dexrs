.class public final Lg0;
.super Lf6;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# instance fields
.field public final f:Lz;


# direct methods
.method public constructor <init>(Lz;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Lo6;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lg0;->f:Lz;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final m()Z
    .registers 1

    .line 1
    const/4 p0, 0x1

    .line 2
    return p0
.end method

.method public final n(Ljava/lang/Throwable;)V
    .registers 16

    .line 1
    invoke-virtual {p0}, Lf6;->l()Lj6;

    .line 2
    .line 3
    .line 4
    move-result-object p1

    .line 5
    iget-object p0, p0, Lg0;->f:Lz;

    .line 6
    .line 7
    invoke-virtual {p0, p1}, Lz;->r(Lj6;)Ljava/lang/Throwable;

    .line 8
    .line 9
    .line 10
    move-result-object v5

    .line 11
    invoke-virtual {p0}, Lz;->w()Z

    .line 12
    .line 13
    .line 14
    move-result p1

    .line 15
    if-eqz p1, :cond_3

    .line 16
    .line 17
    iget-object p1, p0, Lz;->d:Lf1;

    .line 18
    .line 19
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 20
    .line 21
    .line 22
    move-object v1, p1

    .line 23
    check-cast v1, Lk3;

    .line 24
    .line 25
    sget-wide v12, Lk3;->h:J

    .line 26
    .line 27
    :goto_0
    sget-object p1, Li;->a:Lsun/misc/Unsafe;

    .line 28
    .line 29
    invoke-virtual {p1, v1, v12, v13}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object v10

    .line 33
    sget-object v4, Lc3;->c:Lp2;

    .line 34
    .line 35
    invoke-static {v10, v4}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 36
    .line 37
    .line 38
    move-result p1

    .line 39
    if-eqz p1, :cond_1

    .line 40
    .line 41
    :cond_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 42
    .line 43
    sget-wide v2, Lk3;->h:J

    .line 44
    .line 45
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 46
    .line 47
    .line 48
    move-result p1

    .line 49
    if-nez p1, :cond_4

    .line 50
    .line 51
    invoke-virtual {v0, v1, v12, v13}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 52
    .line 53
    .line 54
    move-result-object p1

    .line 55
    if-eq p1, v4, :cond_0

    .line 56
    .line 57
    goto :goto_0

    .line 58
    :cond_1
    instance-of p1, v10, Ljava/lang/Throwable;

    .line 59
    .line 60
    if-nez p1, :cond_4

    .line 61
    .line 62
    :cond_2
    sget-object v6, Li;->a:Lsun/misc/Unsafe;

    .line 63
    .line 64
    sget-wide v8, Lk3;->h:J

    .line 65
    .line 66
    const/4 v11, 0x0

    .line 67
    move-object v7, v1

    .line 68
    invoke-virtual/range {v6 .. v11}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 69
    .line 70
    .line 71
    move-result p1

    .line 72
    if-eqz p1, :cond_5

    .line 73
    .line 74
    :cond_3
    invoke-virtual {p0, v5}, Lz;->n(Ljava/lang/Throwable;)V

    .line 75
    .line 76
    .line 77
    invoke-virtual {p0}, Lz;->w()Z

    .line 78
    .line 79
    .line 80
    move-result p1

    .line 81
    if-nez p1, :cond_4

    .line 82
    .line 83
    invoke-virtual {p0}, Lz;->o()V

    .line 84
    .line 85
    .line 86
    :cond_4
    return-void

    .line 87
    :cond_5
    invoke-virtual {v6, v1, v12, v13}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 88
    .line 89
    .line 90
    move-result-object p1

    .line 91
    if-eq p1, v10, :cond_2

    .line 92
    .line 93
    goto :goto_0
.end method
