.class public final Lr5;
.super Le3;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ls1;


# instance fields
.field public final synthetic b:B

.field public final synthetic c:Lb1;


# direct methods
.method public synthetic constructor <init>(Lb1;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lr5;->b:B

    .line 2
    .line 3
    iput-object p1, p0, Lr5;->c:Lb1;

    .line 4
    .line 5
    const/4 p1, 0x1

    .line 6
    invoke-direct {p0, p1}, Le3;-><init>(I)V

    .line 7
    .line 8
    .line 9
    return-void
.end method


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 16

    .line 1
    iget-byte v0, p0, Lr5;->b:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    iget-object p0, p0, Lr5;->c:Lb1;

    .line 7
    .line 8
    iget-object v0, p0, Lb1;->d:Ljava/lang/Object;

    .line 9
    .line 10
    monitor-enter v0

    .line 11
    :try_start_0
    invoke-virtual {p0, p1}, Lb1;->l(Ljava/lang/Object;)V

    .line 12
    .line 13
    .line 14
    iget-object v1, p0, Lb1;->j:Lp5;

    .line 15
    .line 16
    iget-object v1, v1, Lp5;->a:Ljava/lang/Object;

    .line 17
    .line 18
    check-cast v1, Ls3;

    .line 19
    .line 20
    invoke-virtual {v1, p1}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 21
    .line 22
    .line 23
    move-result-object p1

    .line 24
    if-eqz p1, :cond_5

    .line 25
    .line 26
    instance-of v1, p1, Lx3;

    .line 27
    .line 28
    if-eqz v1, :cond_4

    .line 29
    .line 30
    check-cast p1, Lx3;

    .line 31
    .line 32
    iget-object v1, p1, Lx3;->b:[Ljava/lang/Object;

    .line 33
    .line 34
    iget-object p1, p1, Lx3;->a:[J

    .line 35
    .line 36
    array-length v2, p1

    .line 37
    add-int/lit8 v2, v2, -0x2

    .line 38
    .line 39
    if-ltz v2, :cond_5

    .line 40
    .line 41
    const/4 v3, 0x0

    .line 42
    move v4, v3

    .line 43
    :goto_0
    aget-wide v5, p1, v4

    .line 44
    .line 45
    not-long v7, v5

    .line 46
    const/4 v9, 0x7

    .line 47
    shl-long/2addr v7, v9

    .line 48
    and-long/2addr v7, v5

    .line 49
    const-wide v9, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 50
    .line 51
    .line 52
    .line 53
    .line 54
    and-long/2addr v7, v9

    .line 55
    cmp-long v7, v7, v9

    .line 56
    .line 57
    if-eqz v7, :cond_3

    .line 58
    .line 59
    sub-int v7, v4, v2

    .line 60
    .line 61
    not-int v7, v7

    .line 62
    ushr-int/lit8 v7, v7, 0x1f

    .line 63
    .line 64
    const/16 v8, 0x8

    .line 65
    .line 66
    rsub-int/lit8 v7, v7, 0x8

    .line 67
    .line 68
    move v9, v3

    .line 69
    :goto_1
    if-ge v9, v7, :cond_2

    .line 70
    .line 71
    const-wide/16 v10, 0xff

    .line 72
    .line 73
    and-long/2addr v10, v5

    .line 74
    const-wide/16 v12, 0x80

    .line 75
    .line 76
    cmp-long v10, v10, v12

    .line 77
    .line 78
    if-gez v10, :cond_1

    .line 79
    .line 80
    shl-int/lit8 v10, v4, 0x3

    .line 81
    .line 82
    add-int/2addr v10, v9

    .line 83
    aget-object v10, v1, v10

    .line 84
    .line 85
    if-nez v10, :cond_0

    .line 86
    .line 87
    const/4 v10, 0x0

    .line 88
    invoke-virtual {p0, v10}, Lb1;->l(Ljava/lang/Object;)V

    .line 89
    .line 90
    .line 91
    goto :goto_2

    .line 92
    :cond_0
    new-instance p0, Ljava/lang/ClassCastException;

    .line 93
    .line 94
    invoke-direct {p0}, Ljava/lang/ClassCastException;-><init>()V

    .line 95
    .line 96
    .line 97
    throw p0

    .line 98
    :cond_1
    :goto_2
    shr-long/2addr v5, v8

    .line 99
    add-int/lit8 v9, v9, 0x1

    .line 100
    .line 101
    goto :goto_1

    .line 102
    :cond_2
    if-ne v7, v8, :cond_5

    .line 103
    .line 104
    :cond_3
    if-eq v4, v2, :cond_5

    .line 105
    .line 106
    add-int/lit8 v4, v4, 0x1

    .line 107
    .line 108
    goto :goto_0

    .line 109
    :cond_4
    new-instance p0, Ljava/lang/ClassCastException;

    .line 110
    .line 111
    invoke-direct {p0}, Ljava/lang/ClassCastException;-><init>()V

    .line 112
    .line 113
    .line 114
    throw p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 115
    :cond_5
    monitor-exit v0

    .line 116
    sget-object p0, Ld1;->k:Ld1;

    .line 117
    .line 118
    return-object p0

    .line 119
    :catchall_0
    move-exception p0

    .line 120
    monitor-exit v0

    .line 121
    throw p0

    .line 122
    :pswitch_0
    iget-object p0, p0, Lr5;->c:Lb1;

    .line 123
    .line 124
    invoke-virtual {p0, p1}, Lb1;->m(Ljava/lang/Object;)V

    .line 125
    .line 126
    .line 127
    sget-object p0, Ld1;->k:Ld1;

    .line 128
    .line 129
    return-object p0

    .line 130
    nop

    .line 131
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
