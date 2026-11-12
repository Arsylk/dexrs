# Circular initialisation (DEOBF 4.2, 4.6 rules 2 and 3): Cyc's <clinit> stores X, then
# initialises Cyc2, whose <clinit> calls back into Cyc.readX and Cyc.readX2; X2 is stored
# after that initialisation.
.class public final Lf/Cyc;
.super Ljava/lang/Object;

.field static X:Ljava/lang/String;
.field static X2:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 1
    const-string v0, "x"
    sput-object v0, Lf/Cyc;->X:Ljava/lang/String;
    sget v0, Lf/Cyc2;->Y:I
    const-string v0, "x2"
    sput-object v0, Lf/Cyc;->X2:Ljava/lang/String;
    return-void
.end method

.method static readX()Ljava/lang/String;
    .registers 1
    sget-object v0, Lf/Cyc;->X:Ljava/lang/String;
    return-object v0
.end method

.method static readX2()Ljava/lang/String;
    .registers 1
    sget-object v0, Lf/Cyc;->X2:Ljava/lang/String;
    return-object v0
.end method

.method public static plain()Ljava/lang/String;
    .registers 1
    sget-object v0, Lf/Cyc;->X:Ljava/lang/String;
    return-object v0
.end method
