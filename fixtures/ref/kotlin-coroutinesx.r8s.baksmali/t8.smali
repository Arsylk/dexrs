.class public abstract Lt8;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# static fields
.field public static final synthetic b:J


# instance fields
.field private volatile synthetic _size$volatile:I

.field public a:[La4;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Lt8;

    .line 4
    .line 5
    const-string v2, "_size$volatile"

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
    sput-wide v0, Lt8;->b:J

    .line 16
    .line 17
    return-void
.end method


# virtual methods
.method public final a(La4;)V
    .registers 8

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    move-object v0, p0

    .line 4
    check-cast v0, Lb4;

    .line 5
    .line 6
    invoke-virtual {p1, v0}, La4;->d(Lb4;)V

    .line 7
    .line 8
    .line 9
    iget-object v0, p0, Lt8;->a:[La4;

    .line 10
    .line 11
    if-nez v0, :cond_0

    .line 12
    .line 13
    const/4 v0, 0x4

    .line 14
    new-array v0, v0, [La4;

    .line 15
    .line 16
    iput-object v0, p0, Lt8;->a:[La4;

    .line 17
    .line 18
    goto :goto_0

    .line 19
    :cond_0
    invoke-virtual {p0}, Lt8;->b()I

    .line 20
    .line 21
    .line 22
    move-result v1

    .line 23
    array-length v2, v0

    .line 24
    if-lt v1, v2, :cond_1

    .line 25
    .line 26
    invoke-virtual {p0}, Lt8;->b()I

    .line 27
    .line 28
    .line 29
    move-result v1

    .line 30
    shl-int/lit8 v1, v1, 0x1

    .line 31
    .line 32
    invoke-static {v0, v1}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 33
    .line 34
    .line 35
    move-result-object v0

    .line 36
    check-cast v0, [La4;

    .line 37
    .line 38
    iput-object v0, p0, Lt8;->a:[La4;

    .line 39
    .line 40
    :cond_1
    :goto_0
    invoke-virtual {p0}, Lt8;->b()I

    .line 41
    .line 42
    .line 43
    move-result v1

    .line 44
    add-int/lit8 v2, v1, 0x1

    .line 45
    .line 46
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 47
    .line 48
    sget-wide v4, Lt8;->b:J

    .line 49
    .line 50
    invoke-virtual {v3, p0, v4, v5, v2}, Lsun/misc/Unsafe;->putIntVolatile(Ljava/lang/Object;JI)V

    .line 51
    .line 52
    .line 53
    aput-object p1, v0, v1

    .line 54
    .line 55
    iput v1, p1, La4;->c:I

    .line 56
    .line 57
    invoke-virtual {p0, v1}, Lt8;->d(I)V

    .line 58
    .line 59
    .line 60
    return-void
.end method

.method public final b()I
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lt8;->b:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 6
    .line 7
    .line 8
    move-result p0

    .line 9
    return p0
.end method

.method public final c(I)La4;
    .registers 9

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    iget-object v0, p0, Lt8;->a:[La4;

    .line 4
    .line 5
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 6
    .line 7
    .line 8
    invoke-virtual {p0}, Lt8;->b()I

    .line 9
    .line 10
    .line 11
    move-result v1

    .line 12
    const/4 v2, -0x1

    .line 13
    add-int/2addr v1, v2

    .line 14
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 15
    .line 16
    sget-wide v4, Lt8;->b:J

    .line 17
    .line 18
    invoke-virtual {v3, p0, v4, v5, v1}, Lsun/misc/Unsafe;->putIntVolatile(Ljava/lang/Object;JI)V

    .line 19
    .line 20
    .line 21
    invoke-virtual {p0}, Lt8;->b()I

    .line 22
    .line 23
    .line 24
    move-result v1

    .line 25
    if-ge p1, v1, :cond_3

    .line 26
    .line 27
    invoke-virtual {p0}, Lt8;->b()I

    .line 28
    .line 29
    .line 30
    move-result v1

    .line 31
    invoke-virtual {p0, p1, v1}, Lt8;->e(II)V

    .line 32
    .line 33
    .line 34
    add-int/lit8 v1, p1, -0x1

    .line 35
    .line 36
    div-int/lit8 v1, v1, 0x2

    .line 37
    .line 38
    if-lez p1, :cond_0

    .line 39
    .line 40
    aget-object v3, v0, p1

    .line 41
    .line 42
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 43
    .line 44
    .line 45
    aget-object v4, v0, v1

    .line 46
    .line 47
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 48
    .line 49
    .line 50
    invoke-virtual {v3, v4}, La4;->compareTo(Ljava/lang/Object;)I

    .line 51
    .line 52
    .line 53
    move-result v3

    .line 54
    if-gez v3, :cond_0

    .line 55
    .line 56
    invoke-virtual {p0, p1, v1}, Lt8;->e(II)V

    .line 57
    .line 58
    .line 59
    invoke-virtual {p0, v1}, Lt8;->d(I)V

    .line 60
    .line 61
    .line 62
    goto :goto_1

    .line 63
    :cond_0
    :goto_0
    shl-int/lit8 v1, p1, 0x1

    .line 64
    .line 65
    add-int/lit8 v3, v1, 0x1

    .line 66
    .line 67
    invoke-virtual {p0}, Lt8;->b()I

    .line 68
    .line 69
    .line 70
    move-result v4

    .line 71
    if-ge v3, v4, :cond_3

    .line 72
    .line 73
    iget-object v4, p0, Lt8;->a:[La4;

    .line 74
    .line 75
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 76
    .line 77
    .line 78
    add-int/lit8 v1, v1, 0x2

    .line 79
    .line 80
    invoke-virtual {p0}, Lt8;->b()I

    .line 81
    .line 82
    .line 83
    move-result v5

    .line 84
    if-ge v1, v5, :cond_1

    .line 85
    .line 86
    aget-object v5, v4, v1

    .line 87
    .line 88
    invoke-virtual {v5}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 89
    .line 90
    .line 91
    aget-object v6, v4, v3

    .line 92
    .line 93
    invoke-virtual {v6}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 94
    .line 95
    .line 96
    invoke-virtual {v5, v6}, La4;->compareTo(Ljava/lang/Object;)I

    .line 97
    .line 98
    .line 99
    move-result v5

    .line 100
    if-ltz v5, :cond_2

    .line 101
    .line 102
    :cond_1
    move v1, v3

    .line 103
    :cond_2
    aget-object v3, v4, p1

    .line 104
    .line 105
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 106
    .line 107
    .line 108
    aget-object v4, v4, v1

    .line 109
    .line 110
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 111
    .line 112
    .line 113
    invoke-virtual {v3, v4}, La4;->compareTo(Ljava/lang/Object;)I

    .line 114
    .line 115
    .line 116
    move-result v3

    .line 117
    if-lez v3, :cond_3

    .line 118
    .line 119
    invoke-virtual {p0, p1, v1}, Lt8;->e(II)V

    .line 120
    .line 121
    .line 122
    move p1, v1

    .line 123
    goto :goto_0

    .line 124
    :cond_3
    :goto_1
    invoke-virtual {p0}, Lt8;->b()I

    .line 125
    .line 126
    .line 127
    move-result p1

    .line 128
    aget-object p1, v0, p1

    .line 129
    .line 130
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 131
    .line 132
    .line 133
    sget-boolean v1, La3;->a:Z

    .line 134
    .line 135
    const/4 v1, 0x0

    .line 136
    invoke-virtual {p1, v1}, La4;->d(Lb4;)V

    .line 137
    .line 138
    .line 139
    iput v2, p1, La4;->c:I

    .line 140
    .line 141
    invoke-virtual {p0}, Lt8;->b()I

    .line 142
    .line 143
    .line 144
    move-result p0

    .line 145
    aput-object v1, v0, p0

    .line 146
    .line 147
    return-object p1
.end method

.method public final d(I)V
    .registers 5

    .line 1
    :goto_0
    if-lez p1, :cond_0

    .line 2
    .line 3
    iget-object v0, p0, Lt8;->a:[La4;

    .line 4
    .line 5
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 6
    .line 7
    .line 8
    add-int/lit8 v1, p1, -0x1

    .line 9
    .line 10
    div-int/lit8 v1, v1, 0x2

    .line 11
    .line 12
    aget-object v2, v0, v1

    .line 13
    .line 14
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 15
    .line 16
    .line 17
    aget-object v0, v0, p1

    .line 18
    .line 19
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 20
    .line 21
    .line 22
    invoke-interface {v2, v0}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    .line 23
    .line 24
    .line 25
    move-result v0

    .line 26
    if-gtz v0, :cond_1

    .line 27
    .line 28
    :cond_0
    return-void

    .line 29
    :cond_1
    invoke-virtual {p0, p1, v1}, Lt8;->e(II)V

    .line 30
    .line 31
    .line 32
    move p1, v1

    .line 33
    goto :goto_0
.end method

.method public final e(II)V
    .registers 5

    .line 1
    iget-object p0, p0, Lt8;->a:[La4;

    .line 2
    .line 3
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    aget-object v0, p0, p2

    .line 7
    .line 8
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 9
    .line 10
    .line 11
    aget-object v1, p0, p1

    .line 12
    .line 13
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 14
    .line 15
    .line 16
    aput-object v0, p0, p1

    .line 17
    .line 18
    aput-object v1, p0, p2

    .line 19
    .line 20
    iput p1, v0, La4;->c:I

    .line 21
    .line 22
    iput p2, v1, La4;->c:I

    .line 23
    .line 24
    return-void
.end method
