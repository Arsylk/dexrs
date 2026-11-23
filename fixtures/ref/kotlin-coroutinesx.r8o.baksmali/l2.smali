.class public final Ll2;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Li4;


# instance fields
.field public final synthetic b:B

.field public final synthetic c:Li4;


# direct methods
.method public synthetic constructor <init>(Li4;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Ll2;->b:B

    .line 2
    .line 3
    iput-object p1, p0, Ll2;->c:Li4;

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final b(Lj4;Lg1;)Ljava/lang/Object;
    .registers 14

    .line 1
    iget-byte v0, p0, Ll2;->b:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    iget-object v2, p0, Ll2;->c:Li4;

    .line 6
    .line 7
    const/4 v3, 0x0

    .line 8
    const-string v4, "call to \'resume\' before \'invoke\' with coroutine"

    .line 9
    .line 10
    sget-object v5, Lx1;->b:Lx1;

    .line 11
    .line 12
    const/high16 v6, -0x80000000

    .line 13
    .line 14
    const/4 v7, 0x1

    .line 15
    packed-switch v0, :pswitch_data_0

    .line 16
    .line 17
    .line 18
    instance-of v0, p2, Lm4;

    .line 19
    .line 20
    if-eqz v0, :cond_0

    .line 21
    .line 22
    move-object v0, p2

    .line 23
    check-cast v0, Lm4;

    .line 24
    .line 25
    iget v8, v0, Lm4;->f:I

    .line 26
    .line 27
    and-int v9, v8, v6

    .line 28
    .line 29
    if-eqz v9, :cond_0

    .line 30
    .line 31
    sub-int/2addr v8, v6

    .line 32
    iput v8, v0, Lm4;->f:I

    .line 33
    .line 34
    goto :goto_0

    .line 35
    :cond_0
    new-instance v0, Lm4;

    .line 36
    .line 37
    invoke-direct {v0, p0, p2}, Lm4;-><init>(Ll2;Lg1;)V

    .line 38
    .line 39
    .line 40
    :goto_0
    iget-object p0, v0, Lm4;->e:Ljava/lang/Object;

    .line 41
    .line 42
    iget p2, v0, Lm4;->f:I

    .line 43
    .line 44
    if-eqz p2, :cond_2

    .line 45
    .line 46
    if-ne p2, v7, :cond_1

    .line 47
    .line 48
    iget-object p1, v0, Lm4;->h:Ljava/lang/Object;

    .line 49
    .line 50
    :try_start_0
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V
    :try_end_0
    .catch La; {:try_start_0 .. :try_end_0} :catch_0

    .line 51
    .line 52
    .line 53
    goto :goto_2

    .line 54
    :catch_0
    move-exception p0

    .line 55
    goto :goto_1

    .line 56
    :cond_1
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 57
    .line 58
    .line 59
    move-object v1, v3

    .line 60
    goto :goto_2

    .line 61
    :cond_2
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 62
    .line 63
    .line 64
    new-instance p0, Ljava/lang/Object;

    .line 65
    .line 66
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 67
    .line 68
    .line 69
    new-instance p2, Lf7;

    .line 70
    .line 71
    invoke-direct {p2}, Ljava/lang/Object;-><init>()V

    .line 72
    .line 73
    .line 74
    :try_start_1
    new-instance v3, Lo4;

    .line 75
    .line 76
    invoke-direct {v3, p2, p1, p0}, Lo4;-><init>(Lf7;Lj4;Ljava/lang/Object;)V

    .line 77
    .line 78
    .line 79
    iput-object p0, v0, Lm4;->h:Ljava/lang/Object;

    .line 80
    .line 81
    iput v7, v0, Lm4;->f:I

    .line 82
    .line 83
    invoke-interface {v2, v3, v0}, Li4;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 84
    .line 85
    .line 86
    move-result-object p0
    :try_end_1
    .catch La; {:try_start_1 .. :try_end_1} :catch_1

    .line 87
    if-ne p0, v5, :cond_3

    .line 88
    .line 89
    move-object v1, v5

    .line 90
    goto :goto_2

    .line 91
    :catch_1
    move-exception p1

    .line 92
    move-object v10, p1

    .line 93
    move-object p1, p0

    .line 94
    move-object p0, v10

    .line 95
    :goto_1
    iget-object p2, p0, La;->b:Ljava/lang/Object;

    .line 96
    .line 97
    if-ne p2, p1, :cond_4

    .line 98
    .line 99
    :cond_3
    :goto_2
    return-object v1

    .line 100
    :cond_4
    throw p0

    .line 101
    :pswitch_0
    instance-of v0, p2, Li2;

    .line 102
    .line 103
    if-eqz v0, :cond_5

    .line 104
    .line 105
    move-object v0, p2

    .line 106
    check-cast v0, Li2;

    .line 107
    .line 108
    iget v8, v0, Li2;->f:I

    .line 109
    .line 110
    and-int v9, v8, v6

    .line 111
    .line 112
    if-eqz v9, :cond_5

    .line 113
    .line 114
    sub-int/2addr v8, v6

    .line 115
    iput v8, v0, Li2;->f:I

    .line 116
    .line 117
    goto :goto_3

    .line 118
    :cond_5
    new-instance v0, Li2;

    .line 119
    .line 120
    invoke-direct {v0, p0, p2}, Li2;-><init>(Ll2;Lg1;)V

    .line 121
    .line 122
    .line 123
    :goto_3
    iget-object p0, v0, Li2;->e:Ljava/lang/Object;

    .line 124
    .line 125
    iget p2, v0, Li2;->f:I

    .line 126
    .line 127
    if-eqz p2, :cond_7

    .line 128
    .line 129
    if-ne p2, v7, :cond_6

    .line 130
    .line 131
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 132
    .line 133
    .line 134
    goto :goto_4

    .line 135
    :cond_6
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 136
    .line 137
    .line 138
    move-object v1, v3

    .line 139
    goto :goto_4

    .line 140
    :cond_7
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 141
    .line 142
    .line 143
    new-instance p0, Lk2;

    .line 144
    .line 145
    const/4 p2, 0x0

    .line 146
    invoke-direct {p0, p1, p2}, Lk2;-><init>(Lj4;B)V

    .line 147
    .line 148
    .line 149
    iput v7, v0, Li2;->f:I

    .line 150
    .line 151
    invoke-interface {v2, p0, v0}, Li4;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 152
    .line 153
    .line 154
    move-result-object p0

    .line 155
    if-ne p0, v5, :cond_8

    .line 156
    .line 157
    move-object v1, v5

    .line 158
    :cond_8
    :goto_4
    return-object v1

    .line 159
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
