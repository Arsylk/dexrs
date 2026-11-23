.class public final synthetic Lm0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:Ljava/lang/String;

.field public final synthetic b:I

.field public final synthetic c:Ljava/lang/String;

.field public final synthetic d:I

.field public final synthetic e:I


# direct methods
.method public synthetic constructor <init>(Ljava/lang/String;ILjava/lang/String;II)V
    .registers 6

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lm0;->a:Ljava/lang/String;

    .line 5
    .line 6
    iput p2, p0, Lm0;->b:I

    .line 7
    .line 8
    iput-object p3, p0, Lm0;->c:Ljava/lang/String;

    .line 9
    .line 10
    iput p4, p0, Lm0;->d:I

    .line 11
    .line 12
    iput p5, p0, Lm0;->e:I

    .line 13
    .line 14
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9

    .line 1
    move-object v3, p1

    .line 2
    check-cast v3, Lu0;

    .line 3
    .line 4
    check-cast p2, Ljava/lang/Integer;

    .line 5
    .line 6
    iget p1, p0, Lm0;->d:I

    .line 7
    .line 8
    or-int/lit8 p1, p1, 0x1

    .line 9
    .line 10
    invoke-static {p1}, Lk7;->j(I)I

    .line 11
    .line 12
    .line 13
    move-result v4

    .line 14
    iget-object v0, p0, Lm0;->a:Ljava/lang/String;

    .line 15
    .line 16
    iget v1, p0, Lm0;->b:I

    .line 17
    .line 18
    iget-object v2, p0, Lm0;->c:Ljava/lang/String;

    .line 19
    .line 20
    iget v5, p0, Lm0;->e:I

    .line 21
    .line 22
    invoke-static/range {v0 .. v5}, Lfx/kotlin/compose/ComposeKt;->Label(Ljava/lang/String;ILjava/lang/String;Lu0;II)V

    .line 23
    .line 24
    .line 25
    sget-object p0, Ld1;->k:Ld1;

    .line 26
    .line 27
    return-object p0
.end method
