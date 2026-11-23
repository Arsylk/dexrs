.class public final synthetic Lf0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lv1;


# virtual methods
.method public final b(Lp2;Lx0;Ljava/lang/Integer;)Ljava/lang/Object;
    .registers 4

    .line 1
    invoke-virtual {p3}, Ljava/lang/Integer;->intValue()I

    .line 2
    .line 3
    .line 4
    move-result p0

    .line 5
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 6
    .line 7
    .line 8
    and-int/lit8 p3, p0, 0x6

    .line 9
    .line 10
    if-nez p3, :cond_1

    .line 11
    .line 12
    invoke-virtual {p2, p1}, Lx0;->c(Ljava/lang/Object;)Z

    .line 13
    .line 14
    .line 15
    move-result p3

    .line 16
    if-eqz p3, :cond_0

    .line 17
    .line 18
    const/4 p3, 0x4

    .line 19
    goto :goto_0

    .line 20
    :cond_0
    const/4 p3, 0x2

    .line 21
    :goto_0
    or-int/2addr p0, p3

    .line 22
    :cond_1
    and-int/lit8 p0, p0, 0x13

    .line 23
    .line 24
    const/16 p3, 0x12

    .line 25
    .line 26
    if-ne p0, p3, :cond_2

    .line 27
    .line 28
    invoke-virtual {p2}, Lx0;->p()Z

    .line 29
    .line 30
    .line 31
    move-result p0

    .line 32
    if-eqz p0, :cond_2

    .line 33
    .line 34
    invoke-virtual {p2}, Lx0;->w()V

    .line 35
    .line 36
    .line 37
    goto :goto_1

    .line 38
    :cond_2
    iget-object p0, p1, Lp2;->b:Ljava/lang/String;

    .line 39
    .line 40
    const-string p1, "each "

    .line 41
    .line 42
    invoke-virtual {p1, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 43
    .line 44
    .line 45
    move-result-object p0

    .line 46
    const/4 p1, 0x0

    .line 47
    invoke-static {p0, p2, p1}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 48
    .line 49
    .line 50
    :goto_1
    sget-object p0, Ld1;->k:Ld1;

    .line 51
    .line 52
    return-object p0
.end method
