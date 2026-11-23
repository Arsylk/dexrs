.class public final synthetic Lk0;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:I


# direct methods
.method public synthetic constructor <init>(IB)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lk0;->a:B

    .line 2
    .line 3
    iput p1, p0, Lk0;->b:I

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    iget-byte v0, p0, Lk0;->a:B

    .line 2
    .line 3
    iget p0, p0, Lk0;->b:I

    .line 4
    .line 5
    check-cast p1, Lu0;

    .line 6
    .line 7
    check-cast p2, Ljava/lang/Integer;

    .line 8
    .line 9
    packed-switch v0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    or-int/lit8 p0, p0, 0x1

    .line 13
    .line 14
    invoke-static {p0}, Lk7;->j(I)I

    .line 15
    .line 16
    .line 17
    move-result p0

    .line 18
    invoke-static {p1, p0}, Lfx/kotlin/compose/LambdasKt;->Singletons(Lu0;I)V

    .line 19
    .line 20
    .line 21
    sget-object p0, Ld1;->k:Ld1;

    .line 22
    .line 23
    return-object p0

    .line 24
    :pswitch_0
    or-int/lit8 p0, p0, 0x1

    .line 25
    .line 26
    invoke-static {p0}, Lk7;->j(I)I

    .line 27
    .line 28
    .line 29
    move-result p0

    .line 30
    invoke-static {p1, p0}, Lfx/kotlin/compose/LambdasKt;->Other(Lu0;I)V

    .line 31
    .line 32
    .line 33
    sget-object p0, Ld1;->k:Ld1;

    .line 34
    .line 35
    return-object p0

    .line 36
    :pswitch_1
    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    .line 37
    .line 38
    .line 39
    move-result p2

    .line 40
    and-int/lit8 p2, p2, 0x3

    .line 41
    .line 42
    const/4 v0, 0x2

    .line 43
    if-ne p2, v0, :cond_0

    .line 44
    .line 45
    move-object p2, p1

    .line 46
    check-cast p2, Lx0;

    .line 47
    .line 48
    invoke-virtual {p2}, Lx0;->p()Z

    .line 49
    .line 50
    .line 51
    move-result v0

    .line 52
    if-eqz v0, :cond_0

    .line 53
    .line 54
    invoke-virtual {p2}, Lx0;->w()V

    .line 55
    .line 56
    .line 57
    goto :goto_0

    .line 58
    :cond_0
    new-instance p2, Ljava/lang/StringBuilder;

    .line 59
    .line 60
    const-string v0, "captured "

    .line 61
    .line 62
    invoke-direct {p2, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 63
    .line 64
    .line 65
    invoke-virtual {p2, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 66
    .line 67
    .line 68
    invoke-virtual {p2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 69
    .line 70
    .line 71
    move-result-object p0

    .line 72
    const/4 p2, 0x0

    .line 73
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Lu0;I)V

    .line 74
    .line 75
    .line 76
    :goto_0
    sget-object p0, Ld1;->k:Ld1;

    .line 77
    .line 78
    return-object p0

    .line 79
    :pswitch_2
    or-int/lit8 p0, p0, 0x1

    .line 80
    .line 81
    invoke-static {p0}, Lk7;->j(I)I

    .line 82
    .line 83
    .line 84
    move-result p0

    .line 85
    invoke-static {p1, p0}, Lfx/kotlin/compose/ComposeKt;->Labels(Lu0;I)V

    .line 86
    .line 87
    .line 88
    sget-object p0, Ld1;->k:Ld1;

    .line 89
    .line 90
    return-object p0

    .line 91
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
