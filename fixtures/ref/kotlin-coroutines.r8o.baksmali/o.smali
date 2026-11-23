.class public final Lo;
.super Lx0;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"

# interfaces
.implements Lb0;


# instance fields
.field public final synthetic e:B

.field public f:Z


# direct methods
.method public synthetic constructor <init>(ILc;B)V
    .registers 4

    .line 1
    iput-byte p3, p0, Lo;->e:B

    .line 2
    .line 3
    invoke-direct {p0, p1, p2}, Lx0;-><init>(ILc;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final e(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    iget-byte v0, p0, Lo;->e:B

    .line 2
    .line 3
    sget-object v1, La1;->a:La1;

    .line 4
    .line 5
    check-cast p1, Lc;

    .line 6
    .line 7
    packed-switch v0, :pswitch_data_0

    .line 8
    .line 9
    .line 10
    invoke-virtual {p0, p1}, Lo;->f(Lc;)Lc;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    check-cast p0, Lo;

    .line 15
    .line 16
    invoke-virtual {p0, v1}, Lo;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 17
    .line 18
    .line 19
    move-result-object p0

    .line 20
    return-object p0

    .line 21
    :pswitch_0
    invoke-virtual {p0, p1}, Lo;->f(Lc;)Lc;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    check-cast p0, Lo;

    .line 26
    .line 27
    invoke-virtual {p0, v1}, Lo;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 28
    .line 29
    .line 30
    move-result-object p0

    .line 31
    return-object p0

    .line 32
    :pswitch_1
    invoke-virtual {p0, p1}, Lo;->f(Lc;)Lc;

    .line 33
    .line 34
    .line 35
    move-result-object p0

    .line 36
    check-cast p0, Lo;

    .line 37
    .line 38
    invoke-virtual {p0, v1}, Lo;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object p0

    .line 42
    return-object p0

    .line 43
    :pswitch_2
    invoke-virtual {p0, p1}, Lo;->f(Lc;)Lc;

    .line 44
    .line 45
    .line 46
    move-result-object p0

    .line 47
    check-cast p0, Lo;

    .line 48
    .line 49
    invoke-virtual {p0, v1}, Lo;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 50
    .line 51
    .line 52
    move-result-object p0

    .line 53
    return-object p0

    .line 54
    :pswitch_3
    invoke-virtual {p0, p1}, Lo;->f(Lc;)Lc;

    .line 55
    .line 56
    .line 57
    move-result-object p0

    .line 58
    check-cast p0, Lo;

    .line 59
    .line 60
    invoke-virtual {p0, v1}, Lo;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 61
    .line 62
    .line 63
    move-result-object p0

    .line 64
    return-object p0

    .line 65
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final f(Lc;)Lc;
    .registers 4

    .line 1
    iget-byte p0, p0, Lo;->e:B

    .line 2
    .line 3
    packed-switch p0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance p0, Lo;

    .line 7
    .line 8
    const/4 v0, 0x1

    .line 9
    const/4 v1, 0x4

    .line 10
    invoke-direct {p0, v0, p1, v1}, Lo;-><init>(ILc;B)V

    .line 11
    .line 12
    .line 13
    return-object p0

    .line 14
    :pswitch_0
    new-instance p0, Lo;

    .line 15
    .line 16
    const/4 v0, 0x1

    .line 17
    const/4 v1, 0x3

    .line 18
    invoke-direct {p0, v0, p1, v1}, Lo;-><init>(ILc;B)V

    .line 19
    .line 20
    .line 21
    return-object p0

    .line 22
    :pswitch_1
    new-instance p0, Lo;

    .line 23
    .line 24
    const/4 v0, 0x1

    .line 25
    const/4 v1, 0x2

    .line 26
    invoke-direct {p0, v0, p1, v1}, Lo;-><init>(ILc;B)V

    .line 27
    .line 28
    .line 29
    return-object p0

    .line 30
    :pswitch_2
    new-instance p0, Lo;

    .line 31
    .line 32
    const/4 v0, 0x1

    .line 33
    const/4 v1, 0x1

    .line 34
    invoke-direct {p0, v0, p1, v1}, Lo;-><init>(ILc;B)V

    .line 35
    .line 36
    .line 37
    return-object p0

    .line 38
    :pswitch_3
    new-instance p0, Lo;

    .line 39
    .line 40
    const/4 v0, 0x1

    .line 41
    const/4 v1, 0x0

    .line 42
    invoke-direct {p0, v0, p1, v1}, Lo;-><init>(ILc;B)V

    .line 43
    .line 44
    .line 45
    return-object p0

    .line 46
    nop

    .line 47
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget-byte v0, p0, Lo;->e:B

    .line 2
    .line 3
    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 4
    .line 5
    sget-object v2, Le;->a:Le;

    .line 6
    .line 7
    const/4 v3, 0x1

    .line 8
    packed-switch v0, :pswitch_data_0

    .line 9
    .line 10
    .line 11
    iget-boolean v0, p0, Lo;->f:Z

    .line 12
    .line 13
    if-eqz v0, :cond_1

    .line 14
    .line 15
    if-ne v0, v3, :cond_0

    .line 16
    .line 17
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 18
    .line 19
    .line 20
    goto :goto_0

    .line 21
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 22
    .line 23
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 24
    .line 25
    .line 26
    throw p0

    .line 27
    :cond_1
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 28
    .line 29
    .line 30
    iput-boolean v3, p0, Lo;->f:Z

    .line 31
    .line 32
    invoke-static {p0}, Lfx/kotlin/coroutines/CoroutinesKt;->viaLambda(Lc;)Ljava/lang/Object;

    .line 33
    .line 34
    .line 35
    move-result-object p1

    .line 36
    if-ne p1, v2, :cond_2

    .line 37
    .line 38
    move-object p1, v2

    .line 39
    :cond_2
    :goto_0
    return-object p1

    .line 40
    :pswitch_0
    iget-boolean v0, p0, Lo;->f:Z

    .line 41
    .line 42
    if-eqz v0, :cond_4

    .line 43
    .line 44
    if-ne v0, v3, :cond_3

    .line 45
    .line 46
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 47
    .line 48
    .line 49
    goto :goto_1

    .line 50
    :cond_3
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 51
    .line 52
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 53
    .line 54
    .line 55
    throw p0

    .line 56
    :cond_4
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 57
    .line 58
    .line 59
    iput-boolean v3, p0, Lo;->f:Z

    .line 60
    .line 61
    invoke-static {v3, p0}, Lfx/kotlin/coroutines/CoroutinesKt;->guarded(ZLc;)Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    move-result-object p1

    .line 65
    if-ne p1, v2, :cond_5

    .line 66
    .line 67
    move-object p1, v2

    .line 68
    :cond_5
    :goto_1
    return-object p1

    .line 69
    :pswitch_1
    iget-boolean v0, p0, Lo;->f:Z

    .line 70
    .line 71
    if-eqz v0, :cond_7

    .line 72
    .line 73
    if-ne v0, v3, :cond_6

    .line 74
    .line 75
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 76
    .line 77
    .line 78
    goto :goto_2

    .line 79
    :cond_6
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 80
    .line 81
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 82
    .line 83
    .line 84
    throw p0

    .line 85
    :cond_7
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 86
    .line 87
    .line 88
    iput-boolean v3, p0, Lo;->f:Z

    .line 89
    .line 90
    const/4 p1, 0x0

    .line 91
    invoke-static {p1, p0}, Lfx/kotlin/coroutines/CoroutinesKt;->guarded(ZLc;)Ljava/lang/Object;

    .line 92
    .line 93
    .line 94
    move-result-object p1

    .line 95
    if-ne p1, v2, :cond_8

    .line 96
    .line 97
    move-object p1, v2

    .line 98
    :cond_8
    :goto_2
    return-object p1

    .line 99
    :pswitch_2
    iget-boolean v0, p0, Lo;->f:Z

    .line 100
    .line 101
    if-eqz v0, :cond_a

    .line 102
    .line 103
    if-ne v0, v3, :cond_9

    .line 104
    .line 105
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 106
    .line 107
    .line 108
    goto :goto_3

    .line 109
    :cond_9
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 110
    .line 111
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 112
    .line 113
    .line 114
    throw p0

    .line 115
    :cond_a
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 116
    .line 117
    .line 118
    iput-boolean v3, p0, Lo;->f:Z

    .line 119
    .line 120
    const/4 p1, 0x3

    .line 121
    invoke-static {p1, p0}, Lfx/kotlin/coroutines/CoroutinesKt;->loop(ILc;)Ljava/lang/Object;

    .line 122
    .line 123
    .line 124
    move-result-object p1

    .line 125
    if-ne p1, v2, :cond_b

    .line 126
    .line 127
    move-object p1, v2

    .line 128
    :cond_b
    :goto_3
    return-object p1

    .line 129
    :pswitch_3
    iget-boolean v0, p0, Lo;->f:Z

    .line 130
    .line 131
    if-eqz v0, :cond_d

    .line 132
    .line 133
    if-ne v0, v3, :cond_c

    .line 134
    .line 135
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 136
    .line 137
    .line 138
    goto :goto_4

    .line 139
    :cond_c
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 140
    .line 141
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 142
    .line 143
    .line 144
    throw p0

    .line 145
    :cond_d
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 146
    .line 147
    .line 148
    iput-boolean v3, p0, Lo;->f:Z

    .line 149
    .line 150
    invoke-static {v3, p0}, Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILc;)Ljava/lang/Object;

    .line 151
    .line 152
    .line 153
    move-result-object p1

    .line 154
    if-ne p1, v2, :cond_e

    .line 155
    .line 156
    move-object p1, v2

    .line 157
    :cond_e
    :goto_4
    return-object p1

    .line 158
    nop

    .line 159
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
