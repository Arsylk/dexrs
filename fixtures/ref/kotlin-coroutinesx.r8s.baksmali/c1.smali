.class public abstract Lc1;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# static fields
.field public static final synthetic a:J

.field public static final synthetic b:J

.field public static final synthetic c:I


# instance fields
.field private volatile synthetic _next$volatile:Ljava/lang/Object;

.field private volatile synthetic _prev$volatile:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Lc1;

    .line 4
    .line 5
    const-string v2, "_next$volatile"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v2

    .line 11
    invoke-virtual {v0, v2}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v2

    .line 15
    sput-wide v2, Lc1;->a:J

    .line 16
    .line 17
    const-string v2, "_prev$volatile"

    .line 18
    .line 19
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 20
    .line 21
    .line 22
    move-result-object v1

    .line 23
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 24
    .line 25
    .line 26
    move-result-wide v0

    .line 27
    sput-wide v0, Lc1;->b:J

    .line 28
    .line 29
    return-void
.end method

.method public constructor <init>(Lf0;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lc1;->_prev$volatile:Ljava/lang/Object;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final b()V
    .registers 5

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lc1;->b:J

    .line 4
    .line 5
    const/4 v3, 0x0

    .line 6
    invoke-virtual {v0, p0, v1, v2, v3}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 7
    .line 8
    .line 9
    return-void
.end method

.method public final c()Lc1;
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lc1;->a:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    sget-object v0, Ly7;->a:Lp2;

    .line 10
    .line 11
    if-ne p0, v0, :cond_0

    .line 12
    .line 13
    const/4 p0, 0x0

    .line 14
    return-object p0

    .line 15
    :cond_0
    check-cast p0, Lc1;

    .line 16
    .line 17
    return-object p0
.end method

.method public abstract d()Z
.end method

.method public final e()V
    .registers 11

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    invoke-virtual {p0}, Lc1;->c()Lc1;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    return-void

    .line 10
    :cond_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 11
    .line 12
    sget-wide v1, Lc1;->b:J

    .line 13
    .line 14
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object v0

    .line 18
    check-cast v0, Lc1;

    .line 19
    .line 20
    :goto_0
    if-eqz v0, :cond_1

    .line 21
    .line 22
    invoke-virtual {v0}, Lc1;->d()Z

    .line 23
    .line 24
    .line 25
    move-result v3

    .line 26
    if-eqz v3, :cond_1

    .line 27
    .line 28
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 29
    .line 30
    invoke-virtual {v3, v0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object v0

    .line 34
    check-cast v0, Lc1;

    .line 35
    .line 36
    goto :goto_0

    .line 37
    :cond_1
    sget-boolean v3, La3;->a:Z

    .line 38
    .line 39
    invoke-virtual {p0}, Lc1;->c()Lc1;

    .line 40
    .line 41
    .line 42
    move-result-object v3

    .line 43
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 44
    .line 45
    .line 46
    :cond_2
    move-object v5, v3

    .line 47
    invoke-virtual {v5}, Lc1;->d()Z

    .line 48
    .line 49
    .line 50
    move-result v3

    .line 51
    if-eqz v3, :cond_3

    .line 52
    .line 53
    invoke-virtual {v5}, Lc1;->c()Lc1;

    .line 54
    .line 55
    .line 56
    move-result-object v3

    .line 57
    if-nez v3, :cond_2

    .line 58
    .line 59
    :cond_3
    :goto_1
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 60
    .line 61
    invoke-virtual {v3, v5, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    move-result-object v8

    .line 65
    move-object v3, v8

    .line 66
    check-cast v3, Lc1;

    .line 67
    .line 68
    if-nez v3, :cond_4

    .line 69
    .line 70
    const/4 v3, 0x0

    .line 71
    move-object v9, v3

    .line 72
    goto :goto_2

    .line 73
    :cond_4
    move-object v9, v0

    .line 74
    :cond_5
    :goto_2
    sget-object v4, Li;->a:Lsun/misc/Unsafe;

    .line 75
    .line 76
    sget-wide v6, Lc1;->b:J

    .line 77
    .line 78
    invoke-virtual/range {v4 .. v9}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 79
    .line 80
    .line 81
    move-result v3

    .line 82
    if-eqz v3, :cond_9

    .line 83
    .line 84
    if-eqz v0, :cond_6

    .line 85
    .line 86
    sget-wide v1, Lc1;->a:J

    .line 87
    .line 88
    invoke-virtual {v4, v0, v1, v2, v5}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 89
    .line 90
    .line 91
    :cond_6
    invoke-virtual {v5}, Lc1;->d()Z

    .line 92
    .line 93
    .line 94
    move-result v1

    .line 95
    if-eqz v1, :cond_7

    .line 96
    .line 97
    invoke-virtual {v5}, Lc1;->c()Lc1;

    .line 98
    .line 99
    .line 100
    move-result-object v1

    .line 101
    if-nez v1, :cond_0

    .line 102
    .line 103
    :cond_7
    if-eqz v0, :cond_8

    .line 104
    .line 105
    invoke-virtual {v0}, Lc1;->d()Z

    .line 106
    .line 107
    .line 108
    move-result v0

    .line 109
    if-nez v0, :cond_0

    .line 110
    .line 111
    :cond_8
    return-void

    .line 112
    :cond_9
    invoke-virtual {v4, v5, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 113
    .line 114
    .line 115
    move-result-object v3

    .line 116
    if-eq v3, v8, :cond_5

    .line 117
    .line 118
    goto :goto_1
.end method
