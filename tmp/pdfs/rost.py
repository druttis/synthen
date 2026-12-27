from reportlab.pdfgen.canvas import Canvas
from reportlab.lib.colors import HexColor
import pymupdf as pdf
p='output/pdf/Synthen-Vinterrost.pdf'
c=Canvas(p,pagesize=(595,842));c.setTitle('Så fick Synthen en sångröst')
ink='#142B3B';green='#006F68';white='#FFFFFF'
def box(x,y,w,h,col):
 c.setFillColor(HexColor(col));c.rect(x,842-y-h,w,h,fill=1,stroke=0)
def t(y,s,size=11,font='Helvetica',x=42,col=ink):
 c.setFillColor(HexColor(col));c.setFont(font,size);assert x+c.stringWidth(s,font,size)<570,s;c.drawString(x,842-y,s)
def head(y,s):t(y,s,16,'Helvetica-Bold')
def para(y,*lines):
 for i,line in enumerate(lines):t(y+16*i,line)
b='Helvetica-Bold'
box(0,0,595,147,ink)
t(32,'SYNTHEN    /    DSP                                      UND RAR HUR MÅNGA PAKET JAG FÅR 3'.replace('UND RAR','UNDRAR'),10,b,42,'#81E4D2')
t(76,'Så fick Synthen en sångröst',30,b,42,white)
t(106,'Tio trackerspår styr hur rösten rör sig från ton till ton och formar orden.',12,'Helvetica',42,white)
t(125,'Vid uppspelning skapar DSP-patchen Vinterrost hela rösten utan ljudsamplingar.',12,'Helvetica',42,white)
head(182,'01   Från inspelning till 19 mätvärden')
para(204,'Demucs isolerade sången. Praat och Basic Pitch uppskattade tonhöjden. En spektralanalys','mätte styrkan hos de tio första deltonerna och fördelade resterande ljudenergi på åtta brusband.','Vid 96 BPM och 32 rader per slag får rösten nya styrvärden ungefär var 19,5 millisekund.')
for i,(a,d) in enumerate([('Sångspår','Analys'),('Tracker','10 spår'),('Delat minne','19 värden'),('Vinterrost','Ton + brus')]):
 x=42+i*133;box(x,256,112,49,'#DEF3EE');t(276,a,11,b,x+11,green);t(293,d,10,'Helvetica',x+11)
 if i<3:t(285,'>',13,b,x+119,green)
head(342,'02   Två styrvärden i varje trackercell')
for i,row in enumerate([('Spår','Notfält','Velocity'),('Melodi','Närmaste halvton','Finstämning och vibrato'),('Klang 1 till 5','Delton 1, 3, 5, 7, 9','Delton 2, 4, 6, 8, 10'),('Luft 1 till 4','Brusband 1, 3, 5, 7','Brusband 2, 4, 6, 8')]):
 y=357+i*24;box(42,y,511,24,green if not i else ['#F1F6F7','#E8F0F2'][i%2])
 for x,s in zip([52,184,368],row):t(y+16,s,10.5,b if not i or x==52 else 'Helvetica',x,white if not i else ink)
para(475,'Klang 1 styr till exempel de två lägsta deltonernas nivåer. När en cell triggas skriver spårets','DSP-nod värdena till projektets delade minne. De ligger kvar tills nästa ändring kommer.')
box(507-465,507,511,36,ink)
t(530,'global float fundamental;    global float band[18];',11,'Courier',55,'#8EEADB')
head(578,'03   Så blir det vokaler och konsonanter')
para(601,'Sjung ett långt A och byt till I på samma ton. När du flyttar tungan ändras munhålans resonanser.','Vissa deltoner blir starkare, andra svagare. Vinterrost härmar förändringen med tio sinusvågor','på grundtonen och dess heltalsmultiplar. Åtta bandpassfilter formar vitt brus till bland annat','s-ljud och andetag. FX-lanen jämnar ut styrvärdena och låter vågorna fortsätta mellan raderna.')
box(42,676,511,95,'#FBF0DD')
t(698,'Varför flyter orden ihop?',13,b,54)
for i,s in enumerate(['Vid en grundton på 200 Hz når den tionde deltonen bara 2 000 Hz. Då försvinner en del','av röstens ljusa klang. Modellen följer också bara en ton åt gången. Fler deltoner, tätare','analys och separata körstämmor skulle kunna ge tydligare ord och en fylligare kör.']):t(719+i*16,s,10.7,'Helvetica',54)
t(806,'SYNTHEN    /    VINTERROST                                       HARMONISK SYNTES MED BRUS     1 / 1',9,b,42,green)
c.save()
d=pdf.open(p);assert 'sångröst' in d[0].get_text();d[0].get_pixmap(matrix=pdf.Matrix(.82,.82)).save('tmp/pdfs/view.png')